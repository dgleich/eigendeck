//! A debug-only test MCP server (#217, plan Task 1.1). Scripts and agents drive
//! the real app through it on Linux and macOS: list windows, open decks, run menu
//! items through the real menu handler, read a window's state, and read a saved
//! deck. Compiled only into debug builds, and started only when
//! `EIGENDECK_TEST_MCP=port:token` is set; it listens on 127.0.0.1 and refuses any
//! request without `Authorization: Bearer <token>`.
//!
//! The rule is the e2e seam's: tools read state and drive input, and every action
//! goes through the app's real path (the menu handler, the frontend's own
//! functions). No tool reimplements app logic.
//!
//! The protocol is MCP's JSON-RPC over HTTP POST to /mcp: `initialize`,
//! `tools/list` and `tools/call`, with tool results as one JSON text item.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::Duration;

use once_cell::sync::Lazy;

/// `EIGENDECK_TEST_MCP=port:token` → (port, token). Anything else: off.
pub fn parse_config(value: &str) -> Option<(u16, String)> {
    let (port, token) = value.split_once(':')?;
    let port: u16 = port.parse().ok()?;
    (port != 0 && token.len() >= 8).then(|| (port, token.to_string()))
}

/// Does this `Authorization` header carry the token?
pub fn authorized(header: Option<&str>, token: &str) -> bool {
    header.and_then(|h| h.strip_prefix("Bearer ")) == Some(token)
}

/// The tools, for `tools/list`.
pub fn tool_list() -> Value {
    let tool = |name: &str, description: &str, props: Value, required: &[&str]| {
        json!({ "name": name, "description": description,
                "inputSchema": { "type": "object", "properties": props, "required": required } })
    };
    json!([
        tool("windows", "List the deck windows: label, title, deck file, and whether it has focus.", json!({}), &[]),
        tool("open_deck", "Open a deck file the way Open Recent does, from the deck window in front.",
             json!({ "path": { "type": "string" } }), &["path"]),
        tool("focus", "Bring a window to the front.", json!({ "label": { "type": "string" } }), &["label"]),
        tool("menu", "Run a menu item through the app's menu handler, as a click would.",
             json!({ "id": { "type": "string" } }), &["id"]),
        tool("eval", "Run JavaScript in a window (an async function body) and return its JSON result. For reading state and driving input only.",
             json!({ "label": { "type": "string" }, "js": { "type": "string" } }), &["label", "js"]),
        tool("deck_file", "Summarize a saved deck file read-only: slides with element and asset ids, asset rows, and the cached preview count.",
             json!({ "path": { "type": "string" } }), &["path"]),
        tool("clipboard_types", "The native clipboard's formats, by their platform names.", json!({}), &[]),
        tool("clipboard_read", "Read one format from the native clipboard as base64: envelope, assets, png, text, html, svg or pdf.",
             json!({ "format": { "type": "string" } }), &["format"]),
        tool("clipboard_write", "Replace the native clipboard as another app would: {format: base64} for envelope, assets, png, text, html, svg or pdf.",
             json!({ "formats": { "type": "object" } }), &["formats"]),
    ])
}

/// What the server needs from the app. The real one drives the app; tests use a fake.
pub trait ToolHost {
    fn call(&self, name: &str, args: &Value) -> Result<Value, String>;
}

/// Answer one JSON-RPC request. None for a notification (no `id`).
pub fn handle_rpc(req: &Value, host: &dyn ToolHost) -> Option<Value> {
    let id = req.get("id").cloned()?;
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2025-06-18",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "eigendeck-test", "version": env!("CARGO_PKG_VERSION") },
        })),
        "tools/list" => Ok(json!({ "tools": tool_list() })),
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let out = host.call(name, &args);
            Ok(match out {
                Ok(v) => json!({ "content": [{ "type": "text", "text": v.to_string() }] }),
                Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
            })
        }
        _ => Err(json!({ "code": -32601, "message": format!("unknown method {method}") })),
    };
    Some(match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": e }),
    })
}

/// A read-only summary of a saved deck file.
pub fn deck_file_summary(path: &str) -> Result<Value, String> {
    use rusqlite::{Connection, OpenFlags};
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())?;
    let q = |sql: &str| -> Result<Vec<Vec<Value>>, String> {
        let mut st = conn.prepare(sql).map_err(|e| e.to_string())?;
        let n = st.column_count();
        let rows = st
            .query_map([], |r| {
                (0..n)
                    .map(|i| {
                        Ok(match r.get_ref(i)? {
                            rusqlite::types::ValueRef::Null => Value::Null,
                            rusqlite::types::ValueRef::Integer(v) => json!(v),
                            rusqlite::types::ValueRef::Real(v) => json!(v),
                            rusqlite::types::ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                            rusqlite::types::ValueRef::Blob(b) => json!(b.len()),
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    };
    let slides = q("SELECT id FROM slides WHERE valid_to IS NULL ORDER BY position")?;
    let links = q(
        "SELECT slide_id, element_id FROM slide_elements WHERE valid_to IS NULL ORDER BY z_order",
    )?;
    let elements = q("SELECT id, type, asset_id, data FROM elements WHERE valid_to IS NULL")?;
    let assets = q("SELECT asset_id, hash, size, owner_element_id FROM assets WHERE valid_to IS NULL ORDER BY asset_id")?;
    let cache = q("SELECT COUNT(*) FROM asset_cache")?;
    let by_id: HashMap<String, &Vec<Value>> = elements
        .iter()
        .map(|r| (r[0].as_str().unwrap_or_default().to_string(), r))
        .collect();
    let slides: Vec<Value> = slides
        .iter()
        .map(|s| {
            let sid = s[0].as_str().unwrap_or_default();
            let els: Vec<Value> = links
                .iter()
                .filter(|l| l[0].as_str() == Some(sid))
                .filter_map(|l| by_id.get(l[1].as_str()?))
                .map(|e| {
                    let data: Value = serde_json::from_str(e[3].as_str().unwrap_or("{}")).unwrap_or(Value::Null);
                    json!({ "id": e[0], "type": e[1], "assetId": e[2], "linkId": data.get("linkId") })
                })
                .collect();
            json!({ "id": sid, "elements": els })
        })
        .collect();
    let assets: Vec<Value> = assets
        .iter()
        .map(|a| json!({ "id": a[0], "hash": a[1], "size": a[2], "owner": a[3] }))
        .collect();
    Ok(json!({ "slides": slides, "assets": assets, "cacheRows": cache[0][0] }))
}

// ---------------------------------------------------------------------------
// The live server.

/// Where an `eval` request's answer goes.
type Reply = mpsc::Sender<Result<Value, String>>;
/// Replies to `eval` requests, by request id.
static PENDING: Lazy<Mutex<HashMap<u64, Reply>>> = Lazy::new(|| Mutex::new(HashMap::new()));
static NEXT_ID: Lazy<Mutex<u64>> = Lazy::new(|| Mutex::new(1));

/// The frontend's answer to a `testmcp:eval` request.
#[tauri::command]
pub fn testmcp_reply(id: u64, ok: bool, value: Value) {
    if let Some(tx) = PENDING.lock().unwrap().remove(&id) {
        let _ = tx.send(if ok {
            Ok(value)
        } else {
            Err(value.as_str().unwrap_or("eval failed").to_string())
        });
    }
}

struct AppHost {
    app: tauri::AppHandle,
}

impl AppHost {
    fn eval(&self, label: &str, js: &str) -> Result<Value, String> {
        use tauri::{Emitter, Manager};
        if self.app.get_webview_window(label).is_none() {
            return Err(format!("no window {label}"));
        }
        let id = {
            let mut n = NEXT_ID.lock().unwrap();
            *n += 1;
            *n
        };
        let (tx, rx) = mpsc::channel();
        PENDING.lock().unwrap().insert(id, tx);
        self.app
            .emit_to(label, "testmcp:eval", json!({ "id": id, "js": js }))
            .map_err(|e| e.to_string())?;
        let out = rx.recv_timeout(Duration::from_secs(30));
        PENDING.lock().unwrap().remove(&id);
        out.map_err(|_| format!("eval in {label} timed out"))?
    }
}

impl ToolHost for AppHost {
    fn call(&self, name: &str, args: &Value) -> Result<Value, String> {
        use tauri::Manager;
        let arg = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| format!("missing argument {k}"))
        };
        match name {
            "windows" => {
                let mut out = Vec::new();
                for (label, w) in self.app.webview_windows() {
                    if !crate::decks::is_deck_label(&label) {
                        continue;
                    }
                    out.push(json!({
                        "label": label,
                        "title": w.title().unwrap_or_default(),
                        "focused": w.is_focused().unwrap_or(false),
                        "deckPath": crate::decks::open_deck_path(&crate::decks::DeckKey(label.clone()))
                            .map(|p| p.to_string_lossy().into_owned()),
                    }));
                }
                out.sort_by(|a, b| a["label"].as_str().cmp(&b["label"].as_str()));
                Ok(Value::Array(out))
            }
            "open_deck" => {
                let path = arg("path")?;
                let front = crate::deckwindows::front_deck(&self.app).ok_or("no deck window")?;
                self.eval(
                    &front,
                    &format!(
                        "await window.__eigendeck.openRecent({}); return true;",
                        json!(path)
                    ),
                )
            }
            "focus" => {
                let label = arg("label")?;
                let w = self
                    .app
                    .get_webview_window(&label)
                    .ok_or_else(|| format!("no window {label}"))?;
                w.set_focus().map_err(|e| e.to_string())?;
                crate::deckwindows::note_focused(&label);
                Ok(json!(true))
            }
            "menu" => {
                // Menu items run on the main thread, as a click on the real menu does.
                let (app, id) = (self.app.clone(), arg("id")?);
                let (tx, rx) = std::sync::mpsc::channel();
                self.app
                    .run_on_main_thread(move || {
                        crate::handle_menu(&app, &id);
                        let _ = tx.send(());
                    })
                    .map_err(|e| e.to_string())?;
                rx.recv_timeout(std::time::Duration::from_secs(10))
                    .map_err(|_| "the menu item did not finish".to_string())?;
                Ok(json!(true))
            }
            "eval" => self.eval(&arg("label")?, &arg("js")?),
            "deck_file" => deck_file_summary(&arg("path")?),
            "clipboard_types" => Ok(json!(crate::nativeclip::raw_formats(&self.app)?)),
            "clipboard_read" => {
                use base64::Engine;
                let f = format_named(&arg("format")?)?;
                Ok(json!(crate::nativeclip::read(&self.app, f)?.map(|b| {
                    base64::engine::general_purpose::STANDARD.encode(b)
                })))
            }
            "clipboard_write" => {
                use base64::Engine;
                let formats = args
                    .get("formats")
                    .and_then(Value::as_object)
                    .ok_or("missing argument formats")?;
                let mut reps = Vec::new();
                for (name, data) in formats {
                    let bytes = base64::engine::general_purpose::STANDARD
                        .decode(data.as_str().unwrap_or_default())
                        .map_err(|e| e.to_string())?;
                    reps.push(crate::nativeclip::Rep {
                        format: format_named(name)?,
                        data: bytes,
                    });
                }
                crate::nativeclip::write(&self.app, reps)?;
                Ok(json!(true))
            }
            _ => Err(format!("unknown tool {name}")),
        }
    }
}

/// A clipboard format by its tool name.
fn format_named(name: &str) -> Result<crate::nativeclip::Format, String> {
    use crate::nativeclip::Format;
    Ok(match name {
        "envelope" => Format::Envelope,
        "assets" => Format::Assets,
        "png" => Format::Png,
        "text" => Format::Text,
        "html" => Format::Html,
        "svg" => Format::Svg,
        "pdf" => Format::Pdf,
        _ => return Err(format!("unknown clipboard format {name}")),
    })
}

/// Start the server when `EIGENDECK_TEST_MCP=port:token` is set.
pub fn start(app: &tauri::AppHandle) {
    let Some((port, token)) = std::env::var("EIGENDECK_TEST_MCP")
        .ok()
        .and_then(|v| parse_config(&v))
    else {
        return;
    };
    let server = match tiny_http::Server::http(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[testmcp] could not listen on 127.0.0.1:{port}: {e}");
            return;
        }
    };
    eprintln!("[testmcp] listening on 127.0.0.1:{port}");
    let host = AppHost { app: app.clone() };
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let auth = req
                .headers()
                .iter()
                .find(|h| h.field.equiv("Authorization"))
                .map(|h| h.value.as_str().to_string());
            if req.url() != "/mcp" || !authorized(auth.as_deref(), &token) {
                let _ = req.respond(tiny_http::Response::empty(403));
                continue;
            }
            let mut body = String::new();
            let parsed: Option<Value> = std::io::Read::read_to_string(req.as_reader(), &mut body)
                .ok()
                .and_then(|_| serde_json::from_str(&body).ok());
            let reply = parsed.as_ref().and_then(|v| handle_rpc(v, &host));
            let resp = match reply {
                Some(v) => tiny_http::Response::from_string(v.to_string()).with_header(
                    "Content-Type: application/json"
                        .parse::<tiny_http::Header>()
                        .unwrap(),
                ),
                None => tiny_http::Response::from_string(String::new()).with_status_code(202),
            };
            let _ = req.respond(resp);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake;
    impl ToolHost for Fake {
        fn call(&self, name: &str, args: &Value) -> Result<Value, String> {
            match name {
                "echo" => Ok(args.clone()),
                _ => Err(format!("unknown tool {name}")),
            }
        }
    }

    #[test]
    fn config_needs_a_port_and_a_real_token() {
        assert_eq!(
            parse_config("4567:abcdefgh"),
            Some((4567, "abcdefgh".into()))
        );
        assert_eq!(parse_config("4567:short"), None);
        assert_eq!(parse_config("0:abcdefgh"), None);
        assert_eq!(parse_config("nope"), None);
        assert_eq!(parse_config("99999:abcdefgh"), None);
    }

    #[test]
    fn a_request_without_the_token_is_refused() {
        assert!(authorized(Some("Bearer abcdefgh"), "abcdefgh"));
        assert!(!authorized(Some("Bearer wrongtoken"), "abcdefgh"));
        assert!(!authorized(Some("abcdefgh"), "abcdefgh"));
        assert!(!authorized(None, "abcdefgh"));
    }

    #[test]
    fn rpc_lists_every_tool_and_calls_them() {
        let list = handle_rpc(
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            &Fake,
        )
        .unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "windows",
                "open_deck",
                "focus",
                "menu",
                "eval",
                "deck_file",
                "clipboard_types",
                "clipboard_read",
                "clipboard_write"
            ]
        );

        let ok = handle_rpc(
            &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                                     "params": { "name": "echo", "arguments": { "a": 1 } } }),
            &Fake,
        )
        .unwrap();
        assert_eq!(
            ok["result"]["content"][0]["text"],
            json!({ "a": 1 }).to_string()
        );

        let bad = handle_rpc(
            &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call",
                                      "params": { "name": "nope" } }),
            &Fake,
        )
        .unwrap();
        assert_eq!(bad["result"]["isError"], json!(true));

        let unknown = handle_rpc(
            &json!({ "jsonrpc": "2.0", "id": 4, "method": "bogus" }),
            &Fake,
        )
        .unwrap();
        assert_eq!(unknown["error"]["code"], json!(-32601));

        // A notification (no id) gets no reply.
        assert!(handle_rpc(
            &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            &Fake
        )
        .is_none());
    }

    #[test]
    fn a_saved_deck_is_summarized_read_only() {
        use crate::decks::DeckKey;
        use crate::storage;
        let dir = std::env::temp_dir().join(format!("eigendeck-testmcp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("d.eigendeck");
        let deck = DeckKey("deck-testmcp".into());
        storage::open_memory_db(&deck).unwrap();
        let png = b"\x89PNG\r\n\x1a\nfake".to_vec();
        let json = serde_json::json!({
            "title": "t", "config": {},
            "slides": [{ "id": "s1", "elements": [
                { "id": "i1", "type": "image", "assetId": "a1", "position": { "x": 0, "y": 0, "width": 10, "height": 10 } }
            ] }],
            "assets": [{ "assetId": "a1", "mime": "image/png", "path": "a.png",
                         "data": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &png) }],
        }).to_string();
        storage::db_import_json_in(&deck, json).unwrap();
        storage::save_to_file(&deck, path.to_str().unwrap()).unwrap();
        storage::close_db(&deck).unwrap();

        let s = deck_file_summary(path.to_str().unwrap()).unwrap();
        assert_eq!(s["slides"][0]["id"], "s1");
        assert_eq!(s["slides"][0]["elements"][0]["id"], "i1");
        assert_eq!(s["slides"][0]["elements"][0]["assetId"], "a1");
        assert_eq!(s["assets"][0]["id"], "a1");
        assert_eq!(s["assets"][0]["size"], json!(png.len()));
        assert_eq!(s["cacheRows"], json!(0));
    }
}
