//! Dragging slides from one deck window's slide list into another's (#217, plan
//! Task 4.2).
//!
//! Every deck window lives in this one process, so a slide drag that leaves its
//! window needs no OS drag session. The source window keeps the pointer (it
//! captured it at the press). While the pointer is outside it, the source asks
//! which deck window is under the pointer, and that window shows where the slides
//! would land. On release, the copy is built exactly as Copy builds it
//! (`copy_core`) into a clipboard held in memory, and the target window takes it
//! exactly as Paste takes it (`paste_core`): the same asset rules, the same
//! untrusted-content handling. The system clipboard is never touched.

use crate::clipcmd::{self, CopyRequest, MemoryBoard, PasteResult};
use crate::clipfmt::{ClipKind, ClipSource};
use crate::decks::{self, DeckKey};
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::{Emitter, Manager};

/// A window's content area on screen, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// The deck window under a screen point, never the source. The source window is in
/// front while it is dragged from, so a point on its own frame (title bar, toolbar,
/// border) hides whatever is behind it. Of overlapping windows, the one most
/// recently in front wins.
pub fn window_at(
    x: f64,
    y: f64,
    windows: &[(String, Rect)],
    source: &str,
    source_frame: Option<Rect>,
    front_first: &[String],
) -> Option<(String, Rect)> {
    if source_frame.is_some_and(|f| f.contains(x, y)) {
        return None;
    }
    let hits: Vec<&(String, Rect)> = windows
        .iter()
        .filter(|(l, r)| l != source && r.contains(x, y))
        .collect();
    front_first
        .iter()
        .find_map(|f| hits.iter().find(|(l, _)| l == f))
        .or_else(|| hits.first())
        .map(|(l, r)| (l.clone(), *r))
}

/// The point where a drag is, in the target window's page coordinates.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DragPoint {
    pub x: f64,
    pub y: f64,
    /// Set on the drop: the id the target takes the slides by.
    pub drop_id: Option<u64>,
}

/// Build a drag's copy of `payload` from `source`, as Copy would.
pub fn pack(
    source: &DeckKey,
    payload: Value,
    element_ids: Vec<String>,
    from: ClipSource,
    preamble: Option<String>,
) -> Result<MemoryBoard, String> {
    let board = MemoryBoard::default();
    let req = CopyRequest {
        kind: ClipKind::Slides,
        payload,
        element_ids,
        source: from,
        preamble,
        picture: None,
        plain: None,
        html: None,
    };
    clipcmd::copy_core(&board, source, req, vec![])?;
    Ok(board)
}

/// Take a drag's copy into `target`, as Paste would.
pub fn unpack(
    board: &MemoryBoard,
    target: &DeckKey,
    paste_identity: &str,
    source: &DeckKey,
) -> Result<Option<PasteResult>, String> {
    clipcmd::paste_core(board, target, paste_identity, |_| Some(source.clone()))
}

struct Pending {
    source: DeckKey,
    board: MemoryBoard,
}

/// The latest drop, until its window takes it. A newer drop replaces it, so a drop
/// the target turns down (released over its canvas) holds no memory for long.
static DROP: Lazy<Mutex<Option<(u64, Pending)>>> = Lazy::new(|| Mutex::new(None));
static NEXT_DROP: AtomicU64 = AtomicU64::new(1);
/// The window currently showing a drop point.
static HOVER: Lazy<Mutex<Option<String>>> = Lazy::new(|| Mutex::new(None));

/// The deck windows a drop can reach: shown and not minimized.
fn deck_windows(app: &tauri::AppHandle) -> Vec<(String, Rect)> {
    app.webview_windows()
        .into_iter()
        .filter(|(l, w)| {
            decks::is_deck_label(l)
                && w.is_visible().unwrap_or(false)
                && !w.is_minimized().unwrap_or(true)
        })
        .filter_map(|(l, w)| {
            let s = w.scale_factor().ok()?;
            let p = w.inner_position().ok()?.to_logical::<f64>(s);
            let z = w.inner_size().ok()?.to_logical::<f64>(s);
            Some((
                l,
                Rect {
                    x: p.x,
                    y: p.y,
                    w: z.width,
                    h: z.height,
                },
            ))
        })
        .collect()
}

/// A window's whole frame on screen, in logical pixels.
fn frame_of(w: &tauri::WebviewWindow) -> Option<Rect> {
    let s = w.scale_factor().ok()?;
    let p = w.outer_position().ok()?.to_logical::<f64>(s);
    let z = w.outer_size().ok()?.to_logical::<f64>(s);
    Some(Rect {
        x: p.x,
        y: p.y,
        w: z.width,
        h: z.height,
    })
}

fn target_at(
    app: &tauri::AppHandle,
    source: &tauri::WebviewWindow,
    x: f64,
    y: f64,
) -> Option<(String, Rect)> {
    window_at(
        x,
        y,
        &deck_windows(app),
        source.label(),
        frame_of(source),
        &crate::deckwindows::focus_order(),
    )
}

/// Tell the window showing a drop point, if it is not `keep`, to stop showing it.
fn leave_hover(app: &tauri::AppHandle, keep: Option<&str>) {
    let mut hover = HOVER.lock().unwrap();
    if hover.as_deref() != keep {
        if let Some(old) = hover.take() {
            let _ = app.emit_to(old.as_str(), "slide-drag:leave", ());
        }
        *hover = keep.map(str::to_string);
    }
}

/// The pointer, outside the source window, is at a screen point (logical
/// pixels): the deck window under it shows where the slides would land. Returns
/// that window's label.
#[tauri::command]
pub fn slide_drag_hover(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    screen_x: f64,
    screen_y: f64,
) -> Option<String> {
    let target = target_at(&app, &window, screen_x, screen_y);
    leave_hover(&app, target.as_ref().map(|(l, _)| l.as_str()));
    let (label, r) = target?;
    let _ = app.emit_to(
        label.as_str(),
        "slide-drag:hover",
        DragPoint {
            x: screen_x - r.x,
            y: screen_y - r.y,
            drop_id: None,
        },
    );
    Some(label)
}

/// The drag ended without a drop on another window.
#[tauri::command]
pub fn slide_drag_end(app: tauri::AppHandle) {
    leave_hover(&app, None);
}

/// A drop: where the slides were released, and what they are.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DropRequest {
    pub screen_x: f64,
    pub screen_y: f64,
    pub payload: Value,
    pub element_ids: Vec<String>,
    pub source: ClipSource,
    pub preamble: Option<String>,
}

/// The slides were released at a screen point outside the source window. When a
/// deck window is there, the copy is packed and that window is told to take it.
/// True when a window took the drop.
#[tauri::command]
pub async fn slide_drag_drop(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    request: DropRequest,
) -> Result<bool, String> {
    leave_hover(&app, None);
    let DropRequest {
        screen_x,
        screen_y,
        payload,
        element_ids,
        source,
        preamble,
    } = request;
    let Some((label, r)) = target_at(&app, &window, screen_x, screen_y) else {
        return Ok(false);
    };
    let from = decks::deck_of(&window)?;
    let board = pack(&from, payload, element_ids, source, preamble)?;
    let id = NEXT_DROP.fetch_add(1, Ordering::Relaxed);
    *DROP.lock().unwrap() = Some((
        id,
        Pending {
            source: from,
            board,
        },
    ));
    let _ = app.emit_to(
        label.as_str(),
        "slide-drag:drop",
        DragPoint {
            x: screen_x - r.x,
            y: screen_y - r.y,
            drop_id: Some(id),
        },
    );
    Ok(true)
}

/// The target window takes a drop: its slides, with their assets brought into
/// this deck. None when the drop is gone or holds nothing this version can read.
#[tauri::command]
pub async fn slide_drag_take(
    window: tauri::WebviewWindow,
    drop_id: u64,
    paste_identity: String,
) -> Result<Option<PasteResult>, String> {
    let p = {
        let mut slot = DROP.lock().unwrap();
        match slot.take() {
            Some((id, p)) if id == drop_id => p,
            other => {
                *slot = other;
                return Ok(None);
            }
        }
    };
    // The slides landed here: bring this deck to the front.
    let _ = window.set_focus();
    unpack(
        &p.board,
        &decks::deck_of(&window)?,
        &paste_identity,
        &p.source,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage;
    use serde_json::json;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";

    fn rect(x: f64, y: f64) -> Rect {
        Rect {
            x,
            y,
            w: 100.0,
            h: 100.0,
        }
    }

    #[test]
    fn the_target_is_the_deck_window_under_the_point_never_the_source() {
        let wins = vec![
            ("main".to_string(), rect(0.0, 0.0)),
            ("deck-b".to_string(), rect(200.0, 0.0)),
        ];
        assert_eq!(
            window_at(250.0, 50.0, &wins, "main", None, &[]).map(|w| w.0),
            Some("deck-b".into())
        );
        assert_eq!(window_at(50.0, 50.0, &wins, "main", None, &[]), None);
        assert_eq!(window_at(150.0, 50.0, &wins, "main", None, &[]), None);
        assert_eq!(
            window_at(300.0, 50.0, &wins, "main", None, &[]),
            None,
            "the right edge is outside"
        );
    }

    #[test]
    fn of_overlapping_windows_the_one_in_front_wins() {
        let wins = vec![
            ("main".to_string(), rect(0.0, 0.0)),
            ("deck-b".to_string(), rect(50.0, 0.0)),
            ("deck-c".to_string(), rect(60.0, 0.0)),
        ];
        let front = [
            "main".to_string(),
            "deck-c".to_string(),
            "deck-b".to_string(),
        ];
        assert_eq!(
            window_at(120.0, 50.0, &wins, "main", None, &front).map(|w| w.0),
            Some("deck-c".into())
        );
        let front = [
            "main".to_string(),
            "deck-b".to_string(),
            "deck-c".to_string(),
        ];
        assert_eq!(
            window_at(120.0, 50.0, &wins, "main", None, &front).map(|w| w.0),
            Some("deck-b".into())
        );
    }

    #[test]
    fn the_source_window_s_own_frame_hides_the_windows_behind_it() {
        // B opened 30 to the right and below A, so A's content sits behind B's title bar.
        let wins = vec![
            ("main".to_string(), rect(0.0, 0.0)),
            ("deck-b".to_string(), rect(30.0, 60.0)),
        ];
        let b_frame = Rect {
            x: 30.0,
            y: 30.0,
            w: 100.0,
            h: 130.0,
        };
        assert_eq!(
            window_at(60.0, 40.0, &wins, "deck-b", Some(b_frame), &[]),
            None,
            "over B's title bar"
        );
        assert_eq!(
            window_at(10.0, 40.0, &wins, "deck-b", Some(b_frame), &[]).map(|w| w.0),
            Some("main".into())
        );
    }

    fn deck(name: &str, token: &str, with_asset: bool) -> DeckKey {
        let d = DeckKey(format!("deck-slidedrag-{name}"));
        storage::open_memory_db(&d).unwrap();
        let assets = if with_asset {
            json!([{ "assetId": "a1", "mime": "image/png", "path": "a.png",
                     "data": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, PNG) }])
        } else {
            json!([])
        };
        storage::db_import_json_in(
            &d,
            json!({
                "title": name, "config": { "deckToken": token },
                "slides": [{ "id": "s1", "elements": [] }], "assets": assets,
            })
            .to_string(),
        )
        .unwrap();
        d
    }
    fn assets(d: &DeckKey) -> i64 {
        storage::with_deck(d, |c| {
            c.query_row(
                "SELECT COUNT(*) FROM assets WHERE valid_to IS NULL",
                [],
                |r| r.get(0),
            )
        })
        .unwrap()
    }

    #[test]
    fn a_drag_carries_slides_and_their_assets_into_another_deck() {
        let a = deck("src", "tok-a", true);
        let b = deck("dst", "tok-b", false);
        let payload = json!({ "v": 1, "kind": "slide",
            "slide": { "id": "s1", "elements": [{ "id": "i1", "type": "image", "assetId": "a1" }] } });
        let from = ClipSource {
            deck_token: Some("tok-a".into()),
            path: None,
            paste_identity: Some("id-a".into()),
        };
        let board = pack(&a, payload, vec!["i1".into()], from, None).unwrap();
        let r = unpack(&board, &b, "id-b", &a).unwrap().unwrap();
        assert_eq!(r.kind, ClipKind::Slides);
        assert!(!r.same_deck);
        assert_eq!((r.missing, assets(&b)), (0, 1));
        let id = r.payload["slide"]["elements"][0]["assetId"]
            .as_str()
            .unwrap()
            .to_string();
        let stored: String = storage::with_deck(&b, |c| {
            c.query_row(
                "SELECT asset_id FROM assets WHERE valid_to IS NULL",
                [],
                |r| r.get(0),
            )
        })
        .unwrap();
        assert_eq!(id, stored);
        // Dropping the same slides again stores nothing new.
        let again = pack(&a, json!({ "v": 1, "kind": "slide", "slide": { "id": "s1", "elements": [{ "id": "i1", "type": "image", "assetId": "a1" }] } }),
            vec!["i1".into()], ClipSource { deck_token: Some("tok-a".into()), path: None, paste_identity: Some("id-a".into()) }, None).unwrap();
        unpack(&again, &b, "id-b", &a).unwrap().unwrap();
        assert_eq!(assets(&b), 1);
    }
}
