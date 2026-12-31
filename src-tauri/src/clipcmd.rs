//! Copy and paste through the native clipboard (#217, plan Task 2.4).
//!
//! `clip_copy` writes one copy as the private envelope and blob plus public
//! formats for other apps, in one clipboard write. `clip_peek` says whether the
//! clipboard holds an Eigendeck copy this version can read. `clip_paste` reads
//! it, brings its assets into the deck the paste lands in without duplicates
//! (clipimport), and returns the copied JSON with any asset ids remapped.
//!
//! Freshness needs no counter: another app's copy replaces the whole clipboard,
//! so the envelope is present only while Eigendeck's copy is the latest.
//!
//! The logic runs against a `Board` (the native clipboard in the app, an
//! in-memory one in tests); the commands are thin and async, because the
//! clipboard lives on the UI thread and a synchronous command would already be
//! there, waiting on itself.

use crate::clipfmt::{self, ClipEnvelope, ClipError, ClipKind, ClipSource};
use crate::clipimport;
use crate::decks::DeckKey;
use crate::nativeclip::{Format, Rep};
use crate::storage;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub trait Board {
    fn write(&self, reps: Vec<Rep>) -> Result<(), String>;
    fn read(&self, format: Format) -> Result<Option<Vec<u8>>, String>;
}

struct Native(tauri::AppHandle);
impl Board for Native {
    fn write(&self, reps: Vec<Rep>) -> Result<(), String> {
        crate::nativeclip::write(&self.0, reps)
    }
    fn read(&self, format: Format) -> Result<Option<Vec<u8>>, String> {
        crate::nativeclip::read(&self.0, format)
    }
}

/// A clipboard held in memory: the tests' clipboard, and a slide drag's
/// (slidedrag.rs), which carries a copy from one deck window to another.
#[derive(Default)]
pub struct MemoryBoard(std::sync::Mutex<Vec<Rep>>);
impl Board for MemoryBoard {
    fn write(&self, reps: Vec<Rep>) -> Result<(), String> {
        *self.0.lock().unwrap() = reps;
        Ok(())
    }
    fn read(&self, format: Format) -> Result<Option<Vec<u8>>, String> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .iter()
            .find(|r| r.format == format)
            .map(|r| r.data.clone()))
    }
}

/// What a copy carries besides the deck content.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyRequest {
    pub kind: ClipKind,
    pub payload: Value,
    pub element_ids: Vec<String>,
    pub source: ClipSource,
    pub preamble: Option<String>,
    /// A picture of the copied slide or selection, for other apps.
    pub picture: Option<Vec<u8>>,
    pub plain: Option<String>,
    pub html: Option<String>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CopyInfo {
    pub assets: usize,
    pub blob: bool,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PeekInfo {
    pub kind: Option<ClipKind>,
    /// Made by a newer Eigendeck: paste the public formats instead.
    pub newer: bool,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PasteResult {
    pub kind: ClipKind,
    pub payload: Value,
    pub missing: usize,
    pub preamble: Option<String>,
    pub same_deck: bool,
}

/// Build and write a copy. `image_reps` are an image element's own formats (its
/// SVG or PDF and a PNG), which replace the picture for a single image copy.
pub fn copy_core(
    board: &dyn Board,
    deck: &DeckKey,
    req: CopyRequest,
    image_reps: Vec<Rep>,
) -> Result<CopyInfo, String> {
    let (refs, blob) = clipimport::collect_for_copy(deck, &req.payload, &req.element_ids)?;
    let blob_bytes = clipfmt::encode_blob(&blob);
    let env = ClipEnvelope {
        v: clipfmt::VERSION,
        kind: req.kind,
        payload: req.payload,
        source: req.source,
        assets: refs,
        preamble: req.preamble,
        has_blob: blob_bytes.is_some(),
    };
    let info = CopyInfo {
        assets: env.assets.len(),
        blob: env.has_blob,
    };
    let envelope = clipfmt::encode_envelope(&env);
    if envelope.len() > clipfmt::ENVELOPE_LIMIT {
        // A paste would refuse it, so do not replace the user's clipboard with it.
        return Err("This is too large to copy.".into());
    }
    let mut reps = vec![Rep {
        format: Format::Envelope,
        data: envelope,
    }];
    if let Some(b) = blob_bytes {
        reps.push(Rep {
            format: Format::Assets,
            data: b,
        });
    }
    let has_image_png = image_reps.iter().any(|r| r.format == Format::Png);
    reps.extend(image_reps);
    if !has_image_png {
        if let Some(p) = req.picture.filter(|p| !p.is_empty()) {
            reps.push(Rep {
                format: Format::Png,
                data: p,
            });
        }
    }
    if let Some(t) = req.plain.filter(|t| !t.is_empty()) {
        reps.push(Rep {
            format: Format::Text,
            data: t.into_bytes(),
        });
    }
    if let Some(h) = req.html.filter(|h| !h.is_empty()) {
        reps.push(Rep {
            format: Format::Html,
            data: h.into_bytes(),
        });
    }
    board.write(reps)?;
    Ok(info)
}

pub fn peek_core(board: &dyn Board) -> Result<Option<PeekInfo>, String> {
    let Some(bytes) = board.read(Format::Envelope)? else {
        return Ok(None);
    };
    Ok(match clipfmt::decode_envelope(&bytes) {
        Ok(env) => Some(PeekInfo {
            kind: Some(env.kind),
            newer: false,
        }),
        Err(ClipError::Newer(_)) => Some(PeekInfo {
            kind: None,
            newer: true,
        }),
        Err(e) => {
            eprintln!("[clip] ignoring the clipboard's Eigendeck data: {e}");
            None
        }
    })
}

/// Read the clipboard's Eigendeck copy into `target`. None when there is none,
/// or it is from a newer Eigendeck, or it is malformed: the caller then pastes
/// the public formats. `source_of` finds the open source deck for the clip
/// (by its identity token), when it is not the target itself.
pub fn paste_core(
    board: &dyn Board,
    target: &DeckKey,
    paste_identity: &str,
    source_of: impl Fn(&ClipSource) -> Option<DeckKey>,
) -> Result<Option<PasteResult>, String> {
    let Some(bytes) = board.read(Format::Envelope)? else {
        return Ok(None);
    };
    let env = match clipfmt::decode_envelope(&bytes) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("[clip] not pasting the clipboard's Eigendeck data: {e}");
            return Ok(None);
        }
    };
    let blob = if env.has_blob {
        match board.read(Format::Assets)? {
            Some(b) => match clipfmt::decode_blob(&b, &env) {
                Ok(blob) => Some(blob),
                Err(e) => {
                    eprintln!("[clip] ignoring the clipboard's asset data: {e}");
                    None
                }
            },
            None => None,
        }
    } else {
        None
    };
    let same_deck = env.source.paste_identity.as_deref() == Some(paste_identity);
    let source = if same_deck {
        Some(target.clone())
    } else {
        source_of(&env.source)
    };
    let r = clipimport::import_for_paste(target, &env, blob.as_ref(), source.as_ref(), same_deck)?;
    Ok(Some(PasteResult {
        kind: env.kind,
        payload: r.payload,
        missing: r.missing,
        preamble: env.preamble,
        same_deck,
    }))
}

/// A deck's identity token (config.deckToken).
pub fn deck_token(deck: &DeckKey) -> Option<String> {
    storage::with_deck(deck, |c| {
        c.query_row(
            "SELECT value FROM presentation WHERE key = 'config'",
            [],
            |r| r.get::<_, String>(0),
        )
    })
    .ok()
    .and_then(|cfg| serde_json::from_str::<Value>(&cfg).ok())
    .and_then(|v| {
        v.get("deckToken")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
}

/// The open deck the clip came from: one whose identity token matches. A deck that
/// merely sits at the clip's old path is never used.
pub fn open_source_deck(source: &ClipSource, open: &[DeckKey]) -> Option<DeckKey> {
    let token = source.deck_token.as_deref().filter(|t| !t.is_empty())?;
    open.iter()
        .find(|d| deck_token(d).as_deref() == Some(token))
        .cloned()
}

/// The decks copied from in this run, by paste identity. A deck has no identity
/// token until asset security gives it one, so a copy from an older deck is found
/// by the window it was copied in, and only while that window still holds the
/// same deck file.
#[derive(Default)]
pub struct CopiedFrom(std::collections::HashMap<String, (DeckKey, std::path::PathBuf)>);

impl CopiedFrom {
    pub fn note(&mut self, paste_identity: &str, deck: &DeckKey, path: Option<std::path::PathBuf>) {
        if let Some(path) = path {
            self.0
                .insert(paste_identity.to_string(), (deck.clone(), path));
        }
    }
    pub fn find(
        &self,
        source: &ClipSource,
        path_of: impl Fn(&DeckKey) -> Option<std::path::PathBuf>,
    ) -> Option<DeckKey> {
        let (deck, path) = self.0.get(source.paste_identity.as_deref()?)?;
        (path_of(deck).as_ref() == Some(path)).then(|| deck.clone())
    }
}

static COPIED_FROM: once_cell::sync::Lazy<std::sync::Mutex<CopiedFrom>> =
    once_cell::sync::Lazy::new(Default::default);

/// An image element's own formats for other apps: its SVG, or its PDF and a PNG
/// raster, or a PNG.
fn image_reps(app: &tauri::AppHandle, deck: &DeckKey, payload: &Value) -> Vec<Rep> {
    let els = payload.get("elements").and_then(Value::as_array);
    let Some([el]) = els.map(Vec::as_slice) else {
        return vec![];
    };
    if el.get("type").and_then(Value::as_str) != Some("image") {
        return vec![];
    }
    let Some(id) = el.get("assetId").and_then(Value::as_str) else {
        return vec![];
    };
    let Ok(bytes) = storage::db_get_asset_bytes_by_id(deck, id.to_string()) else {
        return vec![];
    };
    let mime = storage::with_deck(deck, |c| {
        c.query_row(
            "SELECT mime_type FROM assets WHERE asset_id = ?1 AND valid_to IS NULL",
            [id],
            |r| r.get::<_, Option<String>>(0),
        )
    })
    .ok()
    .flatten()
    .unwrap_or_default();
    match mime.as_str() {
        "image/svg+xml" => vec![Rep {
            format: Format::Svg,
            data: bytes,
        }],
        "application/pdf" => {
            let mut reps = Vec::new();
            if let Ok(png) = crate::pdf::render_first_page_png(app, &bytes, 1600, 1200) {
                reps.push(Rep {
                    format: Format::Png,
                    data: png,
                });
            }
            reps.insert(
                0,
                Rep {
                    format: Format::Pdf,
                    data: bytes,
                },
            );
            reps
        }
        "image/png" => vec![Rep {
            format: Format::Png,
            data: bytes,
        }],
        _ => crate::clip::to_png(&bytes)
            .map(|png| {
                vec![Rep {
                    format: Format::Png,
                    data: png,
                }]
            })
            .unwrap_or_default(),
    }
}

#[tauri::command]
pub async fn clip_copy(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    request: CopyRequest,
) -> Result<CopyInfo, String> {
    let deck = crate::decks::deck_of(&window)?;
    if let Some(id) = request.source.paste_identity.as_deref() {
        COPIED_FROM
            .lock()
            .unwrap()
            .note(id, &deck, crate::decks::open_deck_path(&deck));
    }
    let images = image_reps(&app, &deck, &request.payload);
    copy_core(&Native(app), &deck, request, images)
}

#[tauri::command]
pub async fn clip_peek(app: tauri::AppHandle) -> Result<Option<PeekInfo>, String> {
    peek_core(&Native(app))
}

#[tauri::command]
pub async fn clip_paste(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    paste_identity: String,
) -> Result<Option<PasteResult>, String> {
    let target = crate::decks::deck_of(&window)?;
    let open: Vec<DeckKey> = crate::decks::open_deck_paths()
        .into_iter()
        .map(|(d, _)| d)
        .filter(|d| *d != target)
        .collect();
    paste_core(&Native(app), &target, &paste_identity, |s| {
        open_source_deck(s, &open).or_else(|| {
            COPIED_FROM
                .lock()
                .unwrap()
                .find(s, crate::decks::open_deck_path)
        })
    })
}

/// Debug builds only: the clipboard's Eigendeck copy, decoded, for tests to check
/// what a copy wrote. Read-only.
#[cfg(debug_assertions)]
#[tauri::command]
pub async fn clip_debug_envelope(app: tauri::AppHandle) -> Result<Option<Value>, String> {
    let Some(bytes) = crate::nativeclip::read(&app, Format::Envelope)? else {
        return Ok(None);
    };
    let env = clipfmt::decode_envelope(&bytes).map_err(|e| e.to_string())?;
    let blob = crate::nativeclip::read(&app, Format::Assets)?.map(|b| b.len());
    let mut v = serde_json::to_value(env).map_err(|e| e.to_string())?;
    v["blobBytes"] = serde_json::json!(blob);
    Ok(Some(v))
}

/// Debug builds only: replace the native clipboard with plain text, as another
/// app's copy would (tests use it to clear the clipboard and to check freshness).
#[cfg(debug_assertions)]
#[tauri::command]
pub async fn clip_debug_write_text(app: tauri::AppHandle, text: String) -> Result<(), String> {
    crate::nativeclip::write(
        &app,
        vec![Rep {
            format: Format::Text,
            data: text.into_bytes(),
        }],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    type Memory = MemoryBoard;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";

    fn deck(name: &str, token: &str, with_asset: bool) -> DeckKey {
        let d = DeckKey(format!("deck-clipcmd-{name}"));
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
    fn request(identity: &str) -> CopyRequest {
        CopyRequest {
            kind: ClipKind::Elements,
            payload: json!({ "elements": [{ "id": "i1", "type": "image", "assetId": "a1" }] }),
            element_ids: vec!["i1".into()],
            source: ClipSource {
                deck_token: Some("tok-a".into()),
                path: Some("/a.eigendeck".into()),
                paste_identity: Some(identity.into()),
            },
            preamble: Some("\\newcommand{\\R}{\\mathbb{R}}".into()),
            picture: Some(PNG.to_vec()),
            plain: Some("plain".into()),
            html: Some("<b>html</b>".into()),
        }
    }

    #[test]
    fn a_source_without_a_token_is_found_by_its_window_while_that_window_holds_it() {
        let mut copied = CopiedFrom::default();
        let path = std::path::PathBuf::from("/talks/a.eigendeck");
        copied.note("id-a", &DeckKey("deck-x".into()), Some(path.clone()));
        let src = ClipSource {
            deck_token: None,
            path: None,
            paste_identity: Some("id-a".into()),
        };
        assert_eq!(
            copied.find(&src, |_| Some(path.clone())),
            Some(DeckKey("deck-x".into()))
        );
        assert_eq!(
            copied.find(&src, |_| Some("/talks/b.eigendeck".into())),
            None,
            "the window now holds another deck"
        );
        assert_eq!(copied.find(&src, |_| None), None, "the window is closed");
        let other = ClipSource {
            paste_identity: Some("id-z".into()),
            ..src
        };
        assert_eq!(copied.find(&other, |_| Some(path.clone())), None);
    }

    #[test]
    fn a_copy_too_large_to_paste_is_refused_and_leaves_the_clipboard_alone() {
        let a = deck("huge", "tok-a", false);
        let board = Memory::default();
        board
            .write(vec![Rep {
                format: Format::Text,
                data: b"before".to_vec(),
            }])
            .unwrap();
        let mut req = request("id-a");
        req.payload = json!({ "elements": [{ "id": "h1", "type": "html", "html": "x".repeat(clipfmt::ENVELOPE_LIMIT) }] });
        req.element_ids = vec!["h1".into()];
        assert!(copy_core(&board, &a, req, vec![]).is_err());
        assert_eq!(
            board.read(Format::Text).unwrap().as_deref(),
            Some(&b"before"[..])
        );
    }

    #[test]
    fn a_copy_writes_private_and_public_formats_in_one_write() {
        let a = deck("fmt", "tok-a", true);
        let board = Memory::default();
        let info = copy_core(&board, &a, request("id-a"), vec![]).unwrap();
        assert_eq!(
            info,
            CopyInfo {
                assets: 1,
                blob: true
            }
        );
        let formats: Vec<Format> = board.0.lock().unwrap().iter().map(|r| r.format).collect();
        assert_eq!(
            formats,
            [
                Format::Envelope,
                Format::Assets,
                Format::Png,
                Format::Text,
                Format::Html
            ]
        );
        assert_eq!(
            peek_core(&board).unwrap(),
            Some(PeekInfo {
                kind: Some(ClipKind::Elements),
                newer: false
            })
        );
    }

    #[test]
    fn an_image_copy_offers_its_own_formats_instead_of_the_picture() {
        let a = deck("img", "tok-a", true);
        let board = Memory::default();
        let own = vec![
            Rep {
                format: Format::Svg,
                data: b"<svg/>".to_vec(),
            },
            Rep {
                format: Format::Png,
                data: b"own".to_vec(),
            },
        ];
        copy_core(&board, &a, request("id-a"), own).unwrap();
        assert_eq!(
            board.read(Format::Png).unwrap().as_deref(),
            Some(&b"own"[..])
        );
        assert_eq!(
            board.read(Format::Svg).unwrap().as_deref(),
            Some(&b"<svg/>"[..])
        );
    }

    #[test]
    fn pasting_into_the_same_deck_reuses_everything() {
        let a = deck("same", "tok-a", true);
        let board = Memory::default();
        copy_core(&board, &a, request("id-a"), vec![]).unwrap();
        let r = paste_core(&board, &a, "id-a", |_| None).unwrap().unwrap();
        assert!(r.same_deck);
        assert_eq!((r.missing, assets(&a)), (0, 1));
        assert_eq!(r.payload["elements"][0]["assetId"], "a1");
        assert_eq!(
            r.preamble.as_deref(),
            Some("\\newcommand{\\R}{\\mathbb{R}}")
        );
    }

    #[test]
    fn pasting_into_another_deck_brings_the_assets() {
        let a = deck("src", "tok-a", true);
        let b = deck("dst", "tok-b", false);
        let board = Memory::default();
        copy_core(&board, &a, request("id-a"), vec![]).unwrap();
        let r = paste_core(&board, &b, "id-b", |_| None).unwrap().unwrap();
        assert!(!r.same_deck);
        assert_eq!((r.missing, assets(&b)), (0, 1));
    }

    #[test]
    fn a_foreign_copy_afterwards_wins() {
        let a = deck("fresh", "tok-a", true);
        let board = Memory::default();
        copy_core(&board, &a, request("id-a"), vec![]).unwrap();
        board
            .write(vec![Rep {
                format: Format::Text,
                data: b"another app".to_vec(),
            }])
            .unwrap();
        assert_eq!(peek_core(&board).unwrap(), None);
        assert_eq!(paste_core(&board, &a, "id-a", |_| None).unwrap(), None);
    }

    #[test]
    fn a_newer_or_damaged_clip_falls_back_to_the_public_formats() {
        let a = deck("newer", "tok-a", true);
        let board = Memory::default();
        let mut env = serde_json::to_value(ClipEnvelope {
            v: clipfmt::VERSION,
            kind: ClipKind::Elements,
            payload: json!({}),
            source: ClipSource::default(),
            assets: vec![],
            preamble: None,
            has_blob: false,
        })
        .unwrap();
        env["v"] = json!(clipfmt::VERSION + 1);
        board
            .write(vec![Rep {
                format: Format::Envelope,
                data: env.to_string().into_bytes(),
            }])
            .unwrap();
        assert_eq!(
            peek_core(&board).unwrap(),
            Some(PeekInfo {
                kind: None,
                newer: true
            })
        );
        assert_eq!(paste_core(&board, &a, "id-a", |_| None).unwrap(), None);

        board
            .write(vec![Rep {
                format: Format::Envelope,
                data: b"{broken".to_vec(),
            }])
            .unwrap();
        assert_eq!(peek_core(&board).unwrap(), None);
        assert_eq!(paste_core(&board, &a, "id-a", |_| None).unwrap(), None);
    }

    #[test]
    fn a_tampered_blob_is_ignored_and_the_asset_counted_missing() {
        let a = deck("tamper-src", "tok-a", true);
        let b = deck("tamper-dst", "tok-b", false);
        let board = Memory::default();
        copy_core(&board, &a, request("id-a"), vec![]).unwrap();
        {
            let mut reps = board.0.lock().unwrap();
            let blob = reps
                .iter_mut()
                .find(|r| r.format == Format::Assets)
                .unwrap();
            let n = blob.data.len();
            blob.data[n - 1] ^= 0xff; // flip a byte of the image
        }
        let r = paste_core(&board, &b, "id-b", |_| None).unwrap().unwrap();
        assert_eq!((r.missing, assets(&b)), (1, 0));
    }

    #[test]
    fn the_source_deck_is_found_by_its_token_never_by_path() {
        let a = deck("tok-src", "tok-a", true);
        let other = deck("tok-other", "tok-z", true);
        let src = ClipSource {
            deck_token: Some("tok-a".into()),
            path: Some("/somewhere".into()),
            paste_identity: None,
        };
        assert_eq!(open_source_deck(&src, &[other.clone(), a.clone()]), Some(a));
        assert_eq!(open_source_deck(&src, &[other]), None);
        let no_token = ClipSource {
            deck_token: None,
            ..src
        };
        assert_eq!(
            open_source_deck(&no_token, &[deck("tok-x", "", true)]),
            None
        );
    }
}
