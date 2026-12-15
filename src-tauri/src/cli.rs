//! Eigendeck CLI — command-line tool for working with .eigendeck files.
//!
//! Uses eigendeck_lib::storage for all database operations — same code
//! as the GUI app, no duplicated SQL.
//!
//! Usage: eigendeck-cli <file.eigendeck> <verb> [args...]

use serde_json::Value;
use std::env;
use std::process;

// Use the library's storage module
use eigendeck_lib::storage;

/// The CLI's single deck: every storage call works on it.
fn cli_deck() -> storage::DeckKey {
    storage::DeckKey::cli()
}

// Global flag for JSON output
use std::sync::atomic::{AtomicBool, Ordering};
static JSON_OUTPUT: AtomicBool = AtomicBool::new(false);

fn is_json() -> bool { JSON_OUTPUT.load(Ordering::Relaxed) }

fn main() {
    let args: Vec<String> = env::args().collect();

    // Check for --json flag anywhere in args
    let json_flag = args.iter().any(|a| a == "--json");
    JSON_OUTPUT.store(json_flag, Ordering::Relaxed);

    // --force bypasses the "deck is open in the editor" write guard (below).
    let force = args.iter().any(|a| a == "--force");

    // Filter flags from args so they don't interfere with verb parsing
    let args: Vec<String> = args.into_iter().filter(|a| a != "--json" && a != "--force").collect();

    if args.len() < 3 {
        print_usage();
        process::exit(1);
    }

    let db_path = &args[1];
    let verb = &args[2];

    // Guard: refuse to WRITE to a deck that's open in the GUI app. The app keeps
    // a live SQLite WAL connection while a deck is open, so `<deck>-wal`/`-shm`
    // sidecars exist (a clean close removes them). Editing the file underneath
    // the app would be silently clobbered by the app's next save. Check BEFORE
    // open_db (which would create our own sidecars). --force overrides.
    const WRITE_VERBS: &[&str] = &[
        "set-text", "add", "insert", "remove", "move", "edit",
        "import", "store-asset", "compact", "unpack",
    ];
    if WRITE_VERBS.contains(&verb.as_str()) && !force {
        let wal = format!("{}-wal", db_path);
        let shm = format!("{}-shm", db_path);
        if std::path::Path::new(&wal).exists() || std::path::Path::new(&shm).exists() {
            eprintln!("Refusing to edit \"{}\": it looks open in Eigendeck (active WAL sidecar).", db_path);
            eprintln!("Close the deck in the app first. If Eigendeck isn't running, this is a");
            eprintln!("leftover from an unclean shutdown — open the deck and close it cleanly, or");
            eprintln!("re-run with --force (which risks the app's next save overwriting CLI edits).");
            process::exit(1);
        }
    }

    // Open the database using the library. `import` is the CLI's "New Project":
    // it builds a FRESH in-memory deck and atomically writes db_path (see
    // cmd_import), so it must work when db_path does NOT yet exist — and open_db
    // opens EXISTING files only (#103, so a missing Recent entry can't silently
    // create a blank deck). Skip the open-existing step for import; it manages
    // its own DB. All other verbs require the file to be there.
    if verb != "import" {
        if let Err(e) = storage::open_db(&cli_deck(), db_path) {
            eprintln!("Error opening {}: {}", db_path, e);
            process::exit(1);
        }
    }

    let result = match verb.as_str() {
        "info" => cmd_info(),
        "list" => cmd_list(&args[3..]),
        "show" => cmd_show(&args[3..]),
        "outline" => cmd_outline(),
        "search" => cmd_search(&args[3..]),
        "validate" => cmd_validate(),
        "history" => cmd_history(&args[3..]),
        "get-text" => cmd_get_text(&args[3..]),
        "set-text" => cmd_set_text(&args[3..]),
        "add" => cmd_add(&args[3..]),
        "insert" => cmd_insert(&args[3..]),
        "remove" => cmd_remove(&args[3..]),
        "move" => cmd_move(&args[3..]),
        "edit" => cmd_edit(&args[3..]),
        "export" => cmd_export(&args[3..]),
        "import" => cmd_import(db_path, &args[3..]),
        "store-asset" => cmd_store_asset(&args[3..]),
        "compact" => cmd_compact(&args[3..]),
        "unpack" => cmd_unpack(db_path, &args[3..]),
        _ => {
            eprintln!("Unknown verb: {}", verb);
            print_usage();
            process::exit(1);
        }
    };

    // Close DB cleanly
    let _ = storage::close_db(&cli_deck());

    if let Err(e) = result {
        eprintln!("Error: {}", e);
        process::exit(1);
    }
}

fn print_usage() {
    eprintln!(
        "Usage: eigendeck-cli <file.eigendeck> <verb> [args...]

Verbs:
  info                          Show presentation stats
  list slides                   List all slides
  list elements <slide_num>     List elements on a slide (1-based)
  show slide <N>                Show slide details
  show element <id>             Show element details (partial ID match)
  outline                       Print text outline of all slides
  search <query>                Search element text content
  validate                      Check for issues
  history [--limit N]           Show edit history
  get-text <element_id>         Print element text (HTML stripped)
  set-text <element_id> <text>  Set element HTML content
  add slide [--after N]         Add a blank slide
  add text <slide_num> <text>   Add a text element to a slide
  insert slide <N>              Insert blank slide at position N
  remove slide <N>              Remove slide at position N
  remove element <id> [slide]   Remove element from slide
  move slide <from> <to>        Reorder a slide
  move element <id> <x> <y>     Move element to position
  edit element <id> <json>      Update element data (full JSON)
  export json [output.json]     Export as presentation.json
  import json <input.json>      Import from presentation.json
  compact [--all]               Delete history, shrink DB
  unpack [--demos] [--images]   Extract assets

Flags:
  --json                        Machine-readable output (read verbs)
  --force                       Edit even if the deck is open in Eigendeck (risky:
                                the app's next save can overwrite CLI edits)"
    );
}

// ============================================================================
// Helpers — use the library's storage functions via with_db
// ============================================================================

fn strip_html(html: &str) -> String {
    let mut result = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        if c == '<' { in_tag = true; }
        else if c == '>' { in_tag = false; }
        else if !in_tag { result.push(c); }
    }
    result.replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">")
}

// ============================================================================
// Commands — all use storage:: functions from the library
// ============================================================================

fn cmd_info() -> Result<(), String> {
    let json_str = storage::db_load_presentation_in(&cli_deck())?;
    let p: Value = serde_json::from_str(&json_str).map_err(|e| e.to_string())?;

    if is_json() {
        let title = p.get("title").and_then(|v| v.as_str()).unwrap_or("Untitled");
        let slides = p.get("slides").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
        let mut el_count = 0;
        if let Some(sl) = p.get("slides").and_then(|v| v.as_array()) {
            for s in sl { el_count += s.get("elements").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0); }
        }
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "title": title, "slides": slides, "elements": el_count, "config": p.get("config"),
        })).unwrap());
        return Ok(());
    }

    let title = p.get("title").and_then(|v| v.as_str()).unwrap_or("Untitled");
    let slides = p.get("slides").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
    let config = p.get("config").unwrap_or(&Value::Null);
    let author = config.get("author").and_then(|v| v.as_str()).unwrap_or("");
    let venue = config.get("venue").and_then(|v| v.as_str()).unwrap_or("");

    let mut el_count = 0;
    if let Some(sl) = p.get("slides").and_then(|v| v.as_array()) {
        for s in sl {
            el_count += s.get("elements").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
        }
    }

    println!("{}", title);
    println!("  Slides: {}", slides);
    println!("  Elements: {}", el_count);
    if !author.is_empty() { println!("  Author: {}", author); }
    if !venue.is_empty() { println!("  Venue: {}", venue); }
    Ok(())
}

fn cmd_list(args: &[String]) -> Result<(), String> {
    let what = args.first().map(|s| s.as_str()).unwrap_or("slides");
    let json_str = storage::db_load_presentation_in(&cli_deck())?;
    let p: Value = serde_json::from_str(&json_str).map_err(|e| e.to_string())?;
    let slides = p.get("slides").and_then(|v| v.as_array()).ok_or("No slides")?;

    if is_json() {
        match what {
            "slides" => {
                let summary: Vec<Value> = slides.iter().enumerate().map(|(i, s)| {
                    serde_json::json!({
                        "index": i + 1,
                        "id": s.get("id"),
                        "layout": s.get("layout"),
                        "groupId": s.get("groupId"),
                        "elementCount": s.get("elements").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0),
                    })
                }).collect();
                println!("{}", serde_json::to_string_pretty(&summary).unwrap());
            }
            "elements" => {
                let num: usize = args.get(1).and_then(|s| s.parse().ok()).ok_or("Usage: list elements <N>")?;
                let slide = slides.get(num - 1).ok_or("Slide not found")?;
                println!("{}", serde_json::to_string_pretty(slide.get("elements").unwrap_or(&Value::Null)).unwrap());
            }
            _ => return Err(format!("Unknown: list {}", what)),
        }
        return Ok(());
    }

    match what {
        "slides" => {
            for (i, s) in slides.iter().enumerate() {
                let id = s.get("id").and_then(|v| v.as_str()).unwrap_or("?");
                let el_count = s.get("elements").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
                let layout = s.get("layout").and_then(|v| v.as_str()).unwrap_or("default");
                let group = s.get("groupId").and_then(|v| v.as_str()).map(|g| format!(" [group {}]", &g[..8.min(g.len())])).unwrap_or_default();
                println!("  {:>3}. {} {:>2} els  {}{}", i + 1, &id[..8.min(id.len())], el_count, layout, group);
            }
        }
        "elements" => {
            let num: usize = args.get(1).and_then(|s| s.parse().ok()).ok_or("Usage: list elements <N>")?;
            let slide = slides.get(num - 1).ok_or("Slide not found")?;
            let elements = slide.get("elements").and_then(|v| v.as_array()).ok_or("No elements")?;
            for (i, el) in elements.iter().enumerate() {
                let id = el.get("id").and_then(|v| v.as_str()).unwrap_or("?");
                let t = el.get("type").and_then(|v| v.as_str()).unwrap_or("?");
                let preset = el.get("preset").and_then(|v| v.as_str()).map(|p| format!(" ({})", p)).unwrap_or_default();
                let html = el.get("html").and_then(|v| v.as_str()).unwrap_or("");
                let text = strip_html(html);
                let preview = if text.len() > 50 { format!("{}...", &text[..50]) } else { text };
                println!("  {:>2}. {} {}{} \"{}\"", i, &id[..8.min(id.len())], t, preset, preview);
            }
        }
        _ => return Err(format!("Unknown: list {}", what)),
    }
    Ok(())
}

fn cmd_show(args: &[String]) -> Result<(), String> {
    let what = args.first().map(|s| s.as_str()).ok_or("Usage: show <slide|element> <id>")?;
    let json_str = storage::db_load_presentation_in(&cli_deck())?;
    let p: Value = serde_json::from_str(&json_str).map_err(|e| e.to_string())?;

    match what {
        "slide" => {
            let num: usize = args.get(1).and_then(|s| s.parse().ok()).ok_or("Usage: show slide <N>")?;
            let slides = p.get("slides").and_then(|v| v.as_array()).ok_or("No slides")?;
            let slide = slides.get(num - 1).ok_or("Slide not found")?;
            println!("{}", serde_json::to_string_pretty(slide).unwrap());
        }
        "element" => {
            let id_prefix = args.get(1).ok_or("Usage: show element <id>")?;
            let slides = p.get("slides").and_then(|v| v.as_array()).ok_or("No slides")?;
            for s in slides {
                if let Some(els) = s.get("elements").and_then(|v| v.as_array()) {
                    for el in els {
                        let eid = el.get("id").and_then(|v| v.as_str()).unwrap_or("");
                        if eid.starts_with(id_prefix.as_str()) {
                            println!("{}", serde_json::to_string_pretty(el).unwrap());
                            return Ok(());
                        }
                    }
                }
            }
            return Err(format!("Element {} not found", id_prefix));
        }
        _ => return Err(format!("Unknown: show {}", what)),
    }
    Ok(())
}

fn cmd_outline() -> Result<(), String> {
    let json_str = storage::db_load_presentation_in(&cli_deck())?;
    let p: Value = serde_json::from_str(&json_str).map_err(|e| e.to_string())?;
    let slides = p.get("slides").and_then(|v| v.as_array()).ok_or("No slides")?;

    for (i, s) in slides.iter().enumerate() {
        let group = if s.get("groupId").is_some() { " [build]" } else { "" };
        println!("Slide {}{}:", i + 1, group);
        if let Some(els) = s.get("elements").and_then(|v| v.as_array()) {
            for el in els {
                let t = el.get("type").and_then(|v| v.as_str()).unwrap_or("?");
                match t {
                    "text" => {
                        let html = el.get("html").and_then(|v| v.as_str()).unwrap_or("");
                        let text = strip_html(html);
                        let preset = el.get("preset").and_then(|v| v.as_str()).unwrap_or("text");
                        if !text.trim().is_empty() {
                            let (indent, marker) = match preset {
                                "title" => ("  ", "# "),
                                "body" => ("    ", "- "),
                                _ => ("    ", "  "),
                            };
                            for line in text.split('\n') {
                                if !line.trim().is_empty() {
                                    println!("{}{}{}", indent, marker, line.trim());
                                }
                            }
                        }
                    }
                    "image" => {
                        let label = asset_path_for_element(el);
                        println!("    [image: {}]", label);
                    }
                    "demo" | "demo-piece" => {
                        let label = asset_path_for_element(el);
                        println!("    [demo: {}]", label);
                    }
                    _ => {}
                }
            }
        }
        let notes = s.get("notes").and_then(|v| v.as_str()).unwrap_or("");
        if !notes.is_empty() {
            println!("    Notes: {}", &notes[..80.min(notes.len())]);
        }
        println!();
    }
    Ok(())
}

fn cmd_search(args: &[String]) -> Result<(), String> {
    let query = args.join(" ");
    if query.is_empty() { return Err("Usage: search <query>".to_string()); }
    let query_lower = query.to_lowercase();
    let json_str = storage::db_load_presentation_in(&cli_deck())?;
    let p: Value = serde_json::from_str(&json_str).map_err(|e| e.to_string())?;
    let slides = p.get("slides").and_then(|v| v.as_array()).ok_or("No slides")?;

    let mut results: Vec<Value> = Vec::new();
    let mut found = 0;
    for (i, s) in slides.iter().enumerate() {
        if let Some(els) = s.get("elements").and_then(|v| v.as_array()) {
            for el in els {
                let html = el.get("html").and_then(|v| v.as_str()).unwrap_or("");
                let text = strip_html(html);
                if text.to_lowercase().contains(&query_lower) {
                    let id = el.get("id").and_then(|v| v.as_str()).unwrap_or("?");
                    let preset = el.get("preset").and_then(|v| v.as_str()).unwrap_or("?");
                    let lower = text.to_lowercase();
                    if let Some(idx) = lower.find(&query_lower) {
                        let start = idx.saturating_sub(20);
                        let end = (idx + query.len() + 20).min(text.len());
                        if is_json() {
                            results.push(serde_json::json!({
                                "slide": i + 1, "elementId": id, "preset": preset,
                                "context": &text[start..end], "element": el,
                            }));
                        } else {
                            println!("  Slide {}, {} ({}): ...{}...", i + 1, &id[..8.min(id.len())], preset, &text[start..end]);
                        }
                        found += 1;
                    }
                }
            }
        }
    }
    if is_json() {
        println!("{}", serde_json::to_string_pretty(&results).unwrap());
    } else if found == 0 {
        println!("No results for \"{}\"", query);
    } else {
        println!("\n{} match(es)", found);
    }
    Ok(())
}

fn cmd_validate() -> Result<(), String> {
    let json_str = storage::db_load_presentation_in(&cli_deck())?;
    let p: Value = serde_json::from_str(&json_str).map_err(|e| e.to_string())?;
    let slides = p.get("slides").and_then(|v| v.as_array()).ok_or("No slides")?;

    let mut warnings = 0;

    // Check for orphan linkIds
    let mut link_counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for s in slides {
        if let Some(els) = s.get("elements").and_then(|v| v.as_array()) {
            for el in els {
                if let Some(lid) = el.get("linkId").and_then(|v| v.as_str()) {
                    *link_counts.entry(lid.to_string()).or_insert(0) += 1;
                }
            }
        }
    }
    for (lid, count) in &link_counts {
        if *count == 1 {
            println!("  WARN: orphan linkId {}", &lid[..8.min(lid.len())]);
            warnings += 1;
        }
    }

    println!();
    if warnings == 0 { println!("✓ No issues found"); }
    else { println!("0 error(s), {} warning(s)", warnings); }
    Ok(())
}

fn cmd_history(args: &[String]) -> Result<(), String> {
    let limit: i32 = args.iter()
        .find(|a| a.starts_with("--limit="))
        .and_then(|a| a.split('=').nth(1)?.parse().ok())
        .unwrap_or(50);

    let json_str = storage::db_get_history_in(&cli_deck(), limit)?;
    if is_json() {
        println!("{}", json_str);
        return Ok(());
    }
    let events: Vec<Value> = serde_json::from_str(&json_str).unwrap_or_default();

    if events.is_empty() {
        println!("No history.");
        return Ok(());
    }

    for ev in &events {
        let ts = ev.get("timestamp").and_then(|v| v.as_str()).unwrap_or("?");
        let action = ev.get("action").and_then(|v| v.as_str()).unwrap_or("?");
        let id = ev.get("elementId").and_then(|v| v.as_str()).unwrap_or("?");
        let el_type = ev.get("elementType").and_then(|v| v.as_str()).unwrap_or("?");
        let preset = ev.get("preset").and_then(|v| v.as_str()).unwrap_or("");
        let preview = ev.get("preview").and_then(|v| v.as_str()).unwrap_or("");

        let preset_str = if preset.is_empty() { String::new() } else { format!(" ({})", preset) };
        let ts_short = &ts[..ts.len().min(23)];
        println!("  {} {:>7} {} {}{} \"{}\"", ts_short, action, &id[..8.min(id.len())], el_type, preset_str, preview);
    }
    Ok(())
}

fn cmd_get_text(args: &[String]) -> Result<(), String> {
    let id_prefix = args.first().ok_or("Usage: get-text <element_id>")?;
    let json_str = storage::db_load_presentation_in(&cli_deck())?;
    let p: Value = serde_json::from_str(&json_str).map_err(|e| e.to_string())?;

    for s in p.get("slides").and_then(|v| v.as_array()).unwrap_or(&vec![]) {
        for el in s.get("elements").and_then(|v| v.as_array()).unwrap_or(&vec![]) {
            let eid = el.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if eid.starts_with(id_prefix.as_str()) {
                let html = el.get("html").and_then(|v| v.as_str()).unwrap_or("");
                println!("{}", strip_html(html));
                return Ok(());
            }
        }
    }
    Err(format!("Element {} not found", id_prefix))
}

fn cmd_set_text(args: &[String]) -> Result<(), String> {
    let id_prefix = args.first().ok_or("Usage: set-text <element_id> <text>")?;
    let text = args[1..].join(" ");

    // Find the element and update it
    let json_str = storage::db_load_presentation_in(&cli_deck())?;
    let p: Value = serde_json::from_str(&json_str).map_err(|e| e.to_string())?;

    for s in p.get("slides").and_then(|v| v.as_array()).unwrap_or(&vec![]) {
        for el in s.get("elements").and_then(|v| v.as_array()).unwrap_or(&vec![]) {
            let eid = el.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if eid.starts_with(id_prefix.as_str()) {
                let mut updated = el.clone();
                if let Some(obj) = updated.as_object_mut() {
                    obj.insert("html".to_string(), Value::String(text.clone()));
                }
                let link_id = el.get("linkId").and_then(|v| v.as_str()).map(|s| s.to_string());
                let asset_id = el.get("assetId").and_then(|v| v.as_str()).map(|s| s.to_string());
                storage::db_update_element_in(&cli_deck(), eid.to_string(), updated.to_string(), link_id, asset_id)?;
                println!("Updated {}", &eid[..8.min(eid.len())]);
                return Ok(());
            }
        }
    }
    Err(format!("Element {} not found", id_prefix))
}

fn cmd_add(args: &[String]) -> Result<(), String> {
    let what = args.first().map(|s| s.as_str()).ok_or("Usage: add <slide|text> ...")?;
    match what {
        "slide" => {
            let json_str = storage::db_get_slides_in(&cli_deck())?;
            let slides: Vec<Value> = serde_json::from_str(&json_str).unwrap_or_default();
            let pos = slides.len() as i32;
            let id = uuid::Uuid::new_v4().to_string();
            storage::db_add_slide_in(&cli_deck(), id.clone(), pos, None)?;
            println!("Added slide {} at position {}", &id[..8], pos + 1);
        }
        "text" => {
            let slide_num: usize = args.get(1).and_then(|s| s.parse().ok()).ok_or("Usage: add text <slide_num> <text>")?;
            let text = args[2..].join(" ");
            let slides_json = storage::db_get_slides_in(&cli_deck())?;
            let slides: Vec<Value> = serde_json::from_str(&slides_json).unwrap_or_default();
            let slide = slides.get(slide_num - 1).ok_or("Slide not found")?;
            let slide_id = slide.get("id").and_then(|v| v.as_str()).ok_or("Bad slide")?;

            let el_id = uuid::Uuid::new_v4().to_string();
            let el_json = serde_json::json!({
                "id": el_id, "type": "text", "preset": "body", "html": text,
                "position": { "x": 80, "y": 240, "width": 1760, "height": 200 }
            });
            let elements_json = storage::db_get_slide_elements_in(&cli_deck(), slide_id.to_string())?;
            let elements: Vec<Value> = serde_json::from_str(&elements_json).unwrap_or_default();

            storage::db_add_element_in(&cli_deck(), 
                slide_id.to_string(), el_id.clone(), "text".to_string(),
                el_json.to_string(), None, None, elements.len() as i32
            )?;
            println!("Added text element {} to slide {}", &el_id[..8], slide_num);
        }
        _ => return Err(format!("Unknown: add {}", what)),
    }
    Ok(())
}

fn cmd_insert(args: &[String]) -> Result<(), String> {
    if args.first().map(|s| s.as_str()) != Some("slide") {
        return Err("Usage: insert slide <N>".to_string());
    }
    let pos: i32 = args.get(1).and_then(|s| s.parse().ok()).ok_or("Usage: insert slide <N>")?;
    let id = uuid::Uuid::new_v4().to_string();
    storage::db_add_slide_in(&cli_deck(), id.clone(), pos - 1, None)?;
    println!("Inserted slide {} at position {}", &id[..8], pos);
    Ok(())
}

fn cmd_remove(args: &[String]) -> Result<(), String> {
    let what = args.first().map(|s| s.as_str()).ok_or("Usage: remove <slide|element> ...")?;
    match what {
        "slide" => {
            let num: usize = args.get(1).and_then(|s| s.parse().ok()).ok_or("Usage: remove slide <N>")?;
            let slides_json = storage::db_get_slides_in(&cli_deck())?;
            let slides: Vec<Value> = serde_json::from_str(&slides_json).unwrap_or_default();
            let slide = slides.get(num - 1).ok_or("Slide not found")?;
            let slide_id = slide.get("id").and_then(|v| v.as_str()).ok_or("Bad slide")?;
            storage::db_delete_slide_in(&cli_deck(), slide_id.to_string())?;
            println!("Removed slide {}", num);
        }
        "element" => {
            let id_prefix = args.get(1).ok_or("Usage: remove element <id> [slide_num]")?;
            // Find full ID
            let json_str = storage::db_load_presentation_in(&cli_deck())?;
            let p: Value = serde_json::from_str(&json_str).map_err(|e| e.to_string())?;
            for s in p.get("slides").and_then(|v| v.as_array()).unwrap_or(&vec![]) {
                let sid = s.get("id").and_then(|v| v.as_str()).unwrap_or("");
                for el in s.get("elements").and_then(|v| v.as_array()).unwrap_or(&vec![]) {
                    let eid = el.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    if eid.starts_with(id_prefix.as_str()) {
                        storage::db_remove_element_from_slide_in(&cli_deck(), sid.to_string(), eid.to_string())?;
                        println!("Removed {} from slide", &eid[..8.min(eid.len())]);
                        return Ok(());
                    }
                }
            }
            return Err(format!("Element {} not found", id_prefix));
        }
        _ => return Err(format!("Unknown: remove {}", what)),
    }
    Ok(())
}

fn cmd_move(args: &[String]) -> Result<(), String> {
    let what = args.first().map(|s| s.as_str()).ok_or("Usage: move <slide|element> ...")?;
    match what {
        "slide" => {
            let from: usize = args.get(1).and_then(|s| s.parse().ok()).ok_or("Usage: move slide <from> <to>")?;
            let to: i32 = args.get(2).and_then(|s| s.parse().ok()).ok_or("Usage: move slide <from> <to>")?;
            let slides_json = storage::db_get_slides_in(&cli_deck())?;
            let slides: Vec<Value> = serde_json::from_str(&slides_json).unwrap_or_default();
            let slide = slides.get(from - 1).ok_or("Slide not found")?;
            let slide_id = slide.get("id").and_then(|v| v.as_str()).ok_or("Bad slide")?;
            storage::db_move_slide_in(&cli_deck(), slide_id.to_string(), to - 1)?;
            println!("Moved slide {} to position {}", from, to);
        }
        "element" => {
            let id_prefix = args.get(1).ok_or("Usage: move element <id> <x> <y>")?;
            let x: f64 = args.get(2).and_then(|s| s.parse().ok()).ok_or("Usage: move element <id> <x> <y>")?;
            let y: f64 = args.get(3).and_then(|s| s.parse().ok()).ok_or("Usage: move element <id> <x> <y>")?;

            let json_str = storage::db_load_presentation_in(&cli_deck())?;
            let p: Value = serde_json::from_str(&json_str).map_err(|e| e.to_string())?;
            for s in p.get("slides").and_then(|v| v.as_array()).unwrap_or(&vec![]) {
                for el in s.get("elements").and_then(|v| v.as_array()).unwrap_or(&vec![]) {
                    let eid = el.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    if eid.starts_with(id_prefix.as_str()) {
                        let mut updated = el.clone();
                        if let Some(pos) = updated.get_mut("position").and_then(|v| v.as_object_mut()) {
                            pos.insert("x".to_string(), serde_json::json!(x));
                            pos.insert("y".to_string(), serde_json::json!(y));
                        }
                        let link_id = el.get("linkId").and_then(|v| v.as_str()).map(|s| s.to_string());
                        let asset_id = el.get("assetId").and_then(|v| v.as_str()).map(|s| s.to_string());
                        storage::db_update_element_in(&cli_deck(), eid.to_string(), updated.to_string(), link_id, asset_id)?;
                        println!("Moved {} to ({}, {})", &eid[..8.min(eid.len())], x, y);
                        return Ok(());
                    }
                }
            }
            return Err(format!("Element {} not found", id_prefix));
        }
        _ => return Err(format!("Unknown: move {}", what)),
    }
    Ok(())
}

fn cmd_edit(args: &[String]) -> Result<(), String> {
    if args.first().map(|s| s.as_str()) != Some("element") {
        return Err("Usage: edit element <id> <json>".to_string());
    }
    let id_prefix = args.get(1).ok_or("Usage: edit element <id> <json>")?;
    let json_str = args[2..].join(" ");
    let _new_data: Value = serde_json::from_str(&json_str).map_err(|e| format!("Invalid JSON: {}", e))?;

    let export = storage::db_load_presentation_in(&cli_deck())?;
    let p: Value = serde_json::from_str(&export).map_err(|e| e.to_string())?;
    for s in p.get("slides").and_then(|v| v.as_array()).unwrap_or(&vec![]) {
        for el in s.get("elements").and_then(|v| v.as_array()).unwrap_or(&vec![]) {
            let eid = el.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if eid.starts_with(id_prefix.as_str()) {
                let link_id = el.get("linkId").and_then(|v| v.as_str()).map(|s| s.to_string());
                let asset_id = el.get("assetId").and_then(|v| v.as_str()).map(|s| s.to_string());
                storage::db_update_element_in(&cli_deck(), eid.to_string(), json_str.clone(), link_id, asset_id)?;
                println!("Updated {}", &eid[..8.min(eid.len())]);
                return Ok(());
            }
        }
    }
    Err(format!("Element {} not found", id_prefix))
}

fn cmd_export(args: &[String]) -> Result<(), String> {
    let format = args.first().map(|s| s.as_str())
        .ok_or("Usage: export json [output] [--with-assets]")?;
    // --with-assets → self-contained JSON (embeds asset bytes, base64).
    let with_assets = args.iter().any(|a| a == "--with-assets");
    // output = first non-flag arg after the format.
    let output = args.iter().skip(1).find(|a| !a.starts_with("--"));
    match format {
        "json" => {
            let json = if with_assets {
                storage::db_export_json_with_assets_in(&cli_deck())?
            } else {
                storage::db_load_presentation_in(&cli_deck())?
            };
            if let Some(path) = output {
                std::fs::write(path, &json).map_err(|e| e.to_string())?;
                println!("Exported{} to {}", if with_assets { " (with assets)" } else { "" }, path);
            } else {
                println!("{}", json);
            }
        }
        _ => return Err(format!("Unknown format: {} (supported: json)", format)),
    }
    Ok(())
}

/// Reject an `import json` deck whose config omits the fonts / type scale that
/// the GUI's New Project always stamps (createDefaultPresentation:
/// `defaultTitleFont`, `defaultBodyFont`, and the full `textSizes` scale), so a
/// real GUI-authored or -exported deck always passes. We refuse a deck that
/// "floats" on the app defaults instead of storing its own look — a later change
/// to those defaults would silently restyle it (the exact drift new decks avoid
/// by storing their fonts + sizes). The app's on-open migration back-fills a deck
/// opened in the GUI, but the CLI has no editing UI to save through, so it
/// enforces completeness at import time instead.
///
/// This is a PRESENCE / shape check only — it knows no font ids and no size
/// values, so it does not duplicate the font registry or DEFAULT_TEXT_SIZES
/// (those stay single-sourced in the JS/TS layer: lib/fontRegistry.mjs,
/// lib/textSizes.mjs).
fn require_complete_config(pres: &Value) -> Result<(), String> {
    let cfg = match pres.get("config").and_then(|v| v.as_object()) {
        Some(c) => c,
        None => return Err(import_config_error(&["config (object)"])),
    };

    let mut missing: Vec<&str> = Vec::new();

    // Fonts: the two non-empty strings a new deck always stores.
    for key in ["defaultTitleFont", "defaultBodyFont"] {
        let ok = cfg
            .get(key)
            .and_then(|v| v.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        if !ok {
            missing.push(key);
        }
    }

    // Type scale: a non-empty object whose every value is a positive, finite
    // number. Rejects a missing / null / empty `textSizes` and any junk value,
    // without pinning the exact named sizes (forward-compatible if the scale
    // grows a bucket).
    let sizes_ok = cfg
        .get("textSizes")
        .and_then(|v| v.as_object())
        .map(|m| {
            !m.is_empty()
                && m.values()
                    .all(|v| v.as_f64().map(|n| n.is_finite() && n > 0.0).unwrap_or(false))
        })
        .unwrap_or(false);
    if !sizes_ok {
        missing.push("textSizes");
    }

    if missing.is_empty() {
        Ok(())
    } else {
        Err(import_config_error(&missing))
    }
}

fn import_config_error(missing: &[&str]) -> String {
    format!(
        "Refusing to import: deck config is missing required attribute(s): {}. \
A deck imported via `import json` must store its fonts and type scale so its look \
is frozen against future app-default changes (the same fields File \u{2192} New \
stamps). Add them to the JSON's `config`, e.g. \"defaultTitleFont\":\"lato\", \
\"defaultBodyFont\":\"lato\", \"textSizes\":{{\"footnote\":24,\"note\":32,\
\"body\":48,\"title\":62,\"hype\":48}}, then re-import.",
        missing.join(", ")
    )
}

fn cmd_import(db_path: &str, args: &[String]) -> Result<(), String> {
    let format = args.first().map(|s| s.as_str()).ok_or("Usage: import json <input.json>")?;
    if format != "json" { return Err("Usage: import json <input.json>".to_string()); }
    let input = args.get(1).ok_or("Usage: import json <input.json>")?;
    let content = std::fs::read_to_string(input).map_err(|e| format!("Failed to read {}: {}", input, e))?;
    // Validate JSON syntax AND require a complete config (fonts + type scale).
    let pres: Value = serde_json::from_str(&content).map_err(|e| format!("Invalid JSON: {}", e))?;
    require_complete_config(&pres)?;
    // Build the deck in a FRESH in-memory DB, then atomically replace the
    // target file — same model as the GUI's New Project. db_import_json
    // preserves assets, so we must NOT import in place over the existing
    // file (its old assets would survive and collide by path, the dca9005
    // bug); building in empty memory + atomic save gives a true clean slate.
    // main() already opened db_path, and open_memory_db is a no-op while a
    // DB is open, so close first to guarantee a fresh empty in-memory DB.
    storage::close_db(&cli_deck()).map_err(|e| e.to_string())?;
    storage::open_memory_db(&cli_deck()).map_err(|e| e.to_string())?;
    storage::db_import_json_in(&cli_deck(), content)?;
    storage::save_to_file(&cli_deck(), db_path)?;
    println!("Imported from {}", input);
    Ok(())
}

fn cmd_store_asset(args: &[String]) -> Result<(), String> {
    let file_path = args.first().ok_or("Usage: store-asset <file> [--as <path>]")?;
    let as_path = args.iter()
        .position(|a| a == "--as")
        .and_then(|i| args.get(i + 1))
        .map(|s| s.as_str());

    let data = std::fs::read(file_path).map_err(|e| format!("Failed to read {}: {}", file_path, e))?;

    let rel_path = as_path.unwrap_or_else(|| {
        // Derive relative path from filename
        let name = std::path::Path::new(file_path.as_str()).file_name()
            .and_then(|n| n.to_str()).unwrap_or("unknown");
        if file_path.contains("demo") || file_path.ends_with(".html") {
            // Leak a string for the borrow checker
            Box::leak(format!("demos/{}", name).into_boxed_str())
        } else {
            Box::leak(format!("images/{}", name).into_boxed_str())
        }
    });

    let ext = std::path::Path::new(rel_path).extension()
        .and_then(|e| e.to_str()).unwrap_or("bin");
    let mime = match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "html" => "text/html",
        "js" => "application/javascript",
        "json" => "application/json",
        "css" => "text/css",
        _ => "application/octet-stream",
    };

    let _asset_id = storage::db_store_asset_in(&cli_deck(), rel_path.to_string(), data, mime.to_string(), None, None, None, None, None)?;
    println!("Stored {} ({} bytes)", rel_path, std::fs::metadata(file_path).map(|m| m.len()).unwrap_or(0));
    Ok(())
}

fn cmd_compact(args: &[String]) -> Result<(), String> {
    let all = args.iter().any(|a| a == "--all");
    let result = storage::db_compact_in(&cli_deck(), all)?;
    let parsed: Value = serde_json::from_str(&result).unwrap_or(Value::Null);
    let saved = parsed.get("savedBytes").and_then(|v| v.as_i64()).unwrap_or(0);
    println!("Compacted. Saved {} bytes.", saved);
    Ok(())
}

fn cmd_unpack(db_path: &str, args: &[String]) -> Result<(), String> {
    let demos_only = args.iter().any(|a| a == "--demos");
    let images_only = args.iter().any(|a| a == "--images");
    let output_dir = args.iter()
        .position(|a| a == "--output")
        .and_then(|i| args.get(i + 1))
        .map(|s| s.as_str());

    let base_dir = output_dir.unwrap_or_else(|| {
        db_path.strip_suffix(".eigendeck").unwrap_or(db_path)
    });

    if std::path::Path::new(base_dir).exists() && output_dir.is_none() {
        return Err(format!("{} already exists. Use --output <dir>.", base_dir));
    }

    // Get assets via raw SQL (db_get_asset only gets one at a time)
    // This is acceptable since unpack is a bulk operation
    let json_str = storage::db_load_presentation_in(&cli_deck())?;
    let p: Value = serde_json::from_str(&json_str).map_err(|e| e.to_string())?;

    // Collect (asset_id, path) for every asset referenced by a current
    // element. Phase 4: paths live on the asset, not the element — go
    // through assetId and look up the path via storage.
    let mut asset_ids = std::collections::HashSet::new();
    if let Some(slides) = p.get("slides").and_then(|v| v.as_array()) {
        for s in slides {
            if let Some(els) = s.get("elements").and_then(|v| v.as_array()) {
                for el in els {
                    if let Some(id) = el.get("assetId").and_then(|v| v.as_str()) {
                        asset_ids.insert(id.to_string());
                    }
                }
            }
        }
    }

    let mut count = 0;
    for asset_id in &asset_ids {
        let meta = match storage::db_get_asset_meta_by_id_in(&cli_deck(), asset_id.clone()) {
            Ok(Some(m)) => m,
            Ok(None) => { eprintln!("  Warning: asset {} not found in DB", &asset_id[..8.min(asset_id.len())]); continue; }
            Err(e) => { eprintln!("  Warning: asset meta lookup failed: {}", e); continue; }
        };
        let path = match meta.path.as_deref() {
            Some(p) => p,
            None => { eprintln!("  Warning: asset {} has no path label — skipping", &asset_id[..8.min(asset_id.len())]); continue; }
        };
        let is_demo = path.starts_with("demos/");
        let is_image = path.starts_with("images/");
        if demos_only && !is_demo { continue; }
        if images_only && !is_image { continue; }
        match storage::db_get_asset_bytes_by_id(&cli_deck(), asset_id.clone()) {
            Ok(data) => {
                let full_path = format!("{}/{}", base_dir, path);
                let dir = std::path::Path::new(&full_path).parent().unwrap();
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                std::fs::write(&full_path, &data).map_err(|e| e.to_string())?;
                count += 1;
            }
            Err(_) => eprintln!("  Warning: asset {} bytes not found in DB", path),
        }
    }
    println!("Unpacked {} files to {}", count, base_dir);
    Ok(())
}

/// Display label for an element's bound asset. Looks up the path via
/// the assetId column → assets table. Falls back to the (truncated)
/// assetId when there's no path label, and "?" when the element has
/// no assetId at all.
fn asset_path_for_element(el: &Value) -> String {
    let Some(asset_id) = el.get("assetId").and_then(|v| v.as_str()) else {
        return "?".to_string();
    };
    match storage::db_get_asset_meta_by_id_in(&cli_deck(), asset_id.to_string()) {
        Ok(Some(m)) => m.path.unwrap_or_else(|| format!("(asset {})", &asset_id[..8.min(asset_id.len())])),
        _ => format!("(asset {})", &asset_id[..8.min(asset_id.len())]),
    }
}

// UUID helper (minimal, no external crate)
mod uuid {
    use std::fmt;
    pub struct Uuid;
    impl Uuid {
        pub fn new_v4() -> UuidResult {
            use std::time::{SystemTime, UNIX_EPOCH};
            let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
            let a = d.as_nanos();
            use std::sync::atomic::{AtomicU64, Ordering};
            static CTR: AtomicU64 = AtomicU64::new(0);
            let c = CTR.fetch_add(1, Ordering::Relaxed);
            UuidResult(format!("{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
                ((a >> 96) as u32).wrapping_add(c as u32),
                ((a >> 80) as u16) & 0xfff,
                ((a >> 64) as u16) & 0xfff,
                0x8000 | (((a >> 48) as u16) & 0x3fff),
                (a as u64) & 0xffffffffffff))
        }
    }
    pub struct UuidResult(String);
    impl fmt::Display for UuidResult {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "{}", self.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn complete() -> Value {
        json!({
            "slides": [],
            "config": {
                "defaultTitleFont": "lato",
                "defaultBodyFont": "lato",
                "textSizes": { "footnote": 24, "note": 32, "body": 48, "title": 72, "hype": 48 }
            }
        })
    }

    #[test]
    fn accepts_a_complete_deck_config() {
        assert!(require_complete_config(&complete()).is_ok());
    }

    #[test]
    fn rejects_missing_or_nonobject_config() {
        let err = require_complete_config(&json!({ "slides": [] })).unwrap_err();
        assert!(err.contains("config"), "{err}");
        assert!(require_complete_config(&json!({ "config": 3, "slides": [] })).is_err());
    }

    #[test]
    fn rejects_missing_fonts() {
        let mut p = complete();
        p["config"].as_object_mut().unwrap().remove("defaultTitleFont");
        let err = require_complete_config(&p).unwrap_err();
        assert!(err.contains("defaultTitleFont"), "{err}");

        let mut p2 = complete();
        p2["config"]["defaultBodyFont"] = json!("  ");
        assert!(require_complete_config(&p2).unwrap_err().contains("defaultBodyFont"));
    }

    #[test]
    fn rejects_missing_empty_or_junk_text_sizes() {
        let mut p = complete();
        p["config"].as_object_mut().unwrap().remove("textSizes");
        assert!(require_complete_config(&p).unwrap_err().contains("textSizes"));

        let mut empty = complete();
        empty["config"]["textSizes"] = json!({});
        assert!(require_complete_config(&empty).is_err());

        let mut zero = complete();
        zero["config"]["textSizes"] = json!({ "title": 0 });
        assert!(require_complete_config(&zero).is_err());

        let mut junk = complete();
        junk["config"]["textSizes"] = json!({ "title": "big" });
        assert!(require_complete_config(&junk).is_err());
    }
}
