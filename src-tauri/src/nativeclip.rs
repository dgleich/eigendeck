//! The native clipboard with private formats (#217, plan Task 2.2).
//!
//! One write puts every representation of a copy on the system clipboard: the
//! private Eigendeck formats (`clipfmt::FORMAT_ENVELOPE`, `clipfmt::FORMAT_ASSETS`)
//! next to public ones other apps read (a PNG picture, plain text, HTML, and SVG or
//! PDF for an image element). Each platform names the public formats its own way:
//!
//! - macOS: NSPasteboard types (`public.png`, `public.utf8-plain-text`, …).
//! - Linux: GTK clipboard targets (`image/png`, `UTF8_STRING`, …). The data lives
//!   in this process and is served when another app asks, so a copy is gone once
//!   Eigendeck quits unless a clipboard manager kept it (accepted in the spec).
//! - Windows: registered clipboard formats via clipboard-win.
//!
//! `Format` is the shared vocabulary; callers never see platform names.

/// What a representation is, across platforms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// The private envelope (JSON).
    Envelope,
    /// The private asset blob.
    Assets,
    Png,
    Text,
    Html,
    Svg,
    Pdf,
}

impl Format {
    pub const ALL: [Format; 7] =
        [Format::Envelope, Format::Assets, Format::Png, Format::Text, Format::Html, Format::Svg, Format::Pdf];

    /// The platform's names for this format: the first is written (on Linux every
    /// name is offered), any of them is read.
    pub fn names(self) -> &'static [&'static str] {
        use crate::clipfmt::{FORMAT_ASSETS, FORMAT_ENVELOPE};
        match self {
            Format::Envelope => &[FORMAT_ENVELOPE],
            Format::Assets => &[FORMAT_ASSETS],
            #[cfg(target_os = "macos")]
            Format::Png => &["public.png"],
            #[cfg(target_os = "macos")]
            Format::Text => &["public.utf8-plain-text"],
            #[cfg(target_os = "macos")]
            Format::Html => &["public.html"],
            #[cfg(target_os = "macos")]
            Format::Svg => &["public.svg-image"],
            #[cfg(target_os = "macos")]
            Format::Pdf => &["com.adobe.pdf"],
            #[cfg(not(target_os = "macos"))]
            Format::Png => &["image/png"],
            #[cfg(not(target_os = "macos"))]
            Format::Text => &["UTF8_STRING", "text/plain;charset=utf-8", "text/plain", "STRING"],
            #[cfg(not(target_os = "macos"))]
            Format::Html => &["text/html"],
            #[cfg(not(target_os = "macos"))]
            Format::Svg => &["image/svg+xml"],
            #[cfg(not(target_os = "macos"))]
            Format::Pdf => &["application/pdf"],
        }
    }
}

/// One representation of a copy.
#[derive(Clone, Debug, PartialEq)]
pub struct Rep {
    pub format: Format,
    pub data: Vec<u8>,
}

/// Write every representation in one clipboard write, replacing what was there.
pub fn write(app: &tauri::AppHandle, reps: Vec<Rep>) -> Result<(), String> {
    on_clipboard_thread(app, move || platform::write(&reps))
}

/// Read one format, or None when the clipboard does not hold it.
pub fn read(app: &tauri::AppHandle, format: Format) -> Result<Option<Vec<u8>>, String> {
    on_clipboard_thread(app, move || platform::read(format))
}

/// The formats the clipboard holds now, in this module's vocabulary.
pub fn formats(app: &tauri::AppHandle) -> Result<Vec<Format>, String> {
    on_clipboard_thread(app, platform::formats)
}

/// The platform's raw format names on the clipboard (for tests and diagnosis).
pub fn raw_formats(app: &tauri::AppHandle) -> Result<Vec<String>, String> {
    on_clipboard_thread(app, platform::raw_formats)
}

/// macOS and Linux clipboards belong to the UI thread; run there and wait.
fn on_clipboard_thread<T: Send + 'static>(
    app: &tauri::AppHandle,
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let (tx, rx) = std::sync::mpsc::channel();
        app.run_on_main_thread(move || {
            let _ = tx.send(f());
        })
        .map_err(|e| e.to_string())?;
        rx.recv().map_err(|_| "the clipboard thread did not answer".to_string())?
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = app;
        f()
    }
}

// ---------------------------------------------------------------------------
// Linux: GTK's clipboard. Must run on the GTK main thread.

#[cfg(target_os = "linux")]
mod platform {
    use super::{Format, Rep};

    fn clipboard() -> gtk::Clipboard {
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD)
    }

    pub fn write(reps: &[Rep]) -> Result<(), String> {
        // Every name of every format becomes a target; `info` indexes the rep.
        let mut targets = Vec::new();
        for (i, rep) in reps.iter().enumerate() {
            for name in rep.format.names() {
                targets.push(gtk::TargetEntry::new(name, gtk::TargetFlags::empty(), i as u32));
            }
        }
        let data: Vec<Vec<u8>> = reps.iter().map(|r| r.data.clone()).collect();
        let ok = clipboard().set_with_data(&targets, move |_cb, selection, info| {
            if let Some(bytes) = data.get(info as usize) {
                selection.set(&selection.target(), 8, bytes);
            }
        });
        if ok {
            Ok(())
        } else {
            Err("GTK did not take ownership of the clipboard".into())
        }
    }

    pub fn read(format: Format) -> Result<Option<Vec<u8>>, String> {
        let cb = clipboard();
        let present = raw_formats()?;
        for name in format.names() {
            if !present.iter().any(|p| p == name) {
                continue;
            }
            if let Some(sel) = cb.wait_for_contents(&gtk::gdk::Atom::intern(name)) {
                let bytes = sel.data();
                if !bytes.is_empty() {
                    return Ok(Some(bytes));
                }
            }
        }
        Ok(None)
    }

    pub fn raw_formats() -> Result<Vec<String>, String> {
        Ok(clipboard()
            .wait_for_targets()
            .map(|atoms| atoms.iter().map(|a| a.name().to_string()).collect())
            .unwrap_or_default())
    }

    pub fn formats() -> Result<Vec<Format>, String> {
        let present = raw_formats()?;
        Ok(Format::ALL
            .into_iter()
            .filter(|f| f.names().iter().any(|n| present.iter().any(|p| p == n)))
            .collect())
    }
}

// ---------------------------------------------------------------------------
// macOS: NSPasteboard. Runs on the main thread (AppKit).

#[cfg(target_os = "macos")]
mod platform {
    use super::{Format, Rep};
    use objc2_app_kit::NSPasteboard;

    pub fn write(reps: &[Rep]) -> Result<(), String> {
        write_to(&NSPasteboard::generalPasteboard(), reps)
    }
    pub fn read(format: Format) -> Result<Option<Vec<u8>>, String> {
        Ok(read_from(&NSPasteboard::generalPasteboard(), format))
    }
    pub fn raw_formats() -> Result<Vec<String>, String> {
        Ok(raw_from(&NSPasteboard::generalPasteboard()))
    }
    pub fn formats() -> Result<Vec<Format>, String> {
        let present = raw_formats()?;
        Ok(Format::ALL
            .into_iter()
            .filter(|f| f.names().iter().any(|n| present.iter().any(|p| p == n)))
            .collect())
    }

    /// declareTypes first, in preference order, then setData for each: the
    /// documented way to put several types on one pasteboard.
    pub fn write_to(pb: &NSPasteboard, reps: &[Rep]) -> Result<(), String> {
        use objc2_foundation::{NSArray, NSData, NSString};
        pb.clearContents();
        let types: Vec<objc2::rc::Retained<NSString>> =
            reps.iter().map(|r| NSString::from_str(r.format.names()[0])).collect();
        let arr = NSArray::from_retained_slice(&types);
        // declareTypes_owner is unsafe in objc2 for its owner contract; None is safe.
        let _ = unsafe { pb.declareTypes_owner(&arr, None) };
        for (rep, ty) in reps.iter().zip(types.iter()) {
            if !pb.setData_forType(Some(&NSData::with_bytes(&rep.data)), ty) {
                return Err(format!("could not put {} on the pasteboard", rep.format.names()[0]));
            }
        }
        Ok(())
    }

    pub fn read_from(pb: &NSPasteboard, format: Format) -> Option<Vec<u8>> {
        use objc2_foundation::NSString;
        format
            .names()
            .iter()
            .find_map(|n| pb.dataForType(&NSString::from_str(n)).map(|d| d.to_vec()))
            .filter(|b| !b.is_empty())
    }

    pub fn raw_from(pb: &NSPasteboard) -> Vec<String> {
        pb.types().map(|arr| arr.iter().map(|t| t.to_string()).collect()).unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// Windows: the Win32 clipboard. Plain text goes in as CF_UNICODETEXT; every other
// format, private and public, as a registered format holding raw bytes.

#[cfg(target_os = "windows")]
mod platform {
    use super::{Format, Rep};
    use clipboard_win::{raw, Clipboard};

    fn format_id(format: Format) -> Option<u32> {
        match format {
            Format::Text => Some(13), // CF_UNICODETEXT
            _ => raw::register_format(format.names()[0]).map(|n| n.get()),
        }
    }

    pub fn write(reps: &[Rep]) -> Result<(), String> {
        let _open = Clipboard::new_attempts(10).map_err(|e| e.to_string())?;
        raw::empty().map_err(|e| e.to_string())?;
        for rep in reps {
            if rep.format == Format::Text {
                let text = String::from_utf8_lossy(&rep.data);
                raw::set_string_with(&text, clipboard_win::options::NoClear).map_err(|e| e.to_string())?;
            } else {
                let id = format_id(rep.format).ok_or("could not register a clipboard format")?;
                raw::set_without_clear(id, &rep.data).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    pub fn read(format: Format) -> Result<Option<Vec<u8>>, String> {
        let _open = Clipboard::new_attempts(10).map_err(|e| e.to_string())?;
        let Some(id) = format_id(format) else { return Ok(None) };
        if !raw::is_format_avail(id) {
            return Ok(None);
        }
        if format == Format::Text {
            // UTF-8 bytes, converted from the clipboard's UTF-16; drop a trailing NUL.
            let mut out = Vec::new();
            raw::get_string(&mut out).map_err(|e| e.to_string())?;
            while out.last() == Some(&0) {
                out.pop();
            }
            return Ok(Some(out));
        }
        let mut out = Vec::new();
        raw::get_vec(id, &mut out).map_err(|e| e.to_string())?;
        Ok(Some(out))
    }

    pub fn formats() -> Result<Vec<Format>, String> {
        let _open = Clipboard::new_attempts(10).map_err(|e| e.to_string())?;
        Ok(Format::ALL
            .into_iter()
            .filter(|f| format_id(*f).is_some_and(raw::is_format_avail))
            .collect())
    }

    pub fn raw_formats() -> Result<Vec<String>, String> {
        Ok(formats()?.iter().map(|f| f.names()[0].to_string()).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Rep> {
        vec![
            Rep { format: Format::Envelope, data: br#"{"v":1}"#.to_vec() },
            Rep { format: Format::Assets, data: b"EDBLOB1\nbytes".to_vec() },
            Rep { format: Format::Png, data: b"\x89PNG\r\n\x1a\npicture".to_vec() },
            Rep { format: Format::Text, data: "Plain text, caf\u{e9}".as_bytes().to_vec() },
            Rep { format: Format::Html, data: b"<b>hi</b>".to_vec() },
        ]
    }

    /// Linux, under xvfb: write every format, read each back, and see a foreign
    /// copy replace ours (Review Focus 1). One test, because GTK must stay on the
    /// thread that initialized it. Skips without a display.
    #[cfg(target_os = "linux")]
    #[test]
    fn linux_clipboard_round_trips_private_and_public_formats() {
        if std::env::var_os("DISPLAY").is_none() || gtk::init().is_err() {
            eprintln!("skipping: no display");
            return;
        }
        let reps = sample();
        platform::write(&reps).unwrap();
        let present = platform::formats().unwrap();
        for f in [Format::Envelope, Format::Assets, Format::Png, Format::Text, Format::Html] {
            assert!(present.contains(&f), "{f:?} missing from {present:?}");
        }
        for rep in &reps {
            assert_eq!(platform::read(rep.format).unwrap().as_deref(), Some(&rep.data[..]), "{:?}", rep.format);
        }
        assert_eq!(platform::read(Format::Pdf).unwrap(), None);

        // Another app copies plain text: our private formats are gone.
        platform::write(&[Rep { format: Format::Text, data: b"foreign".to_vec() }]).unwrap();
        assert_eq!(platform::read(Format::Envelope).unwrap(), None);
        assert_eq!(platform::read(Format::Text).unwrap().as_deref(), Some(&b"foreign"[..]));
    }

    /// macOS: the same cases on a private, uniquely named pasteboard, so the test
    /// never touches the user's clipboard. Runs in the macOS CI job.
    #[cfg(target_os = "macos")]
    #[test]
    fn mac_pasteboard_round_trips_private_and_public_formats() {
        use objc2_app_kit::NSPasteboard;
        let pb = NSPasteboard::pasteboardWithUniqueName();
        let reps = sample();
        platform::write_to(&pb, &reps).unwrap();
        let present = platform::raw_from(&pb);
        for rep in &reps {
            assert!(present.iter().any(|p| p == rep.format.names()[0]), "{:?} missing from {present:?}", rep.format);
            assert_eq!(platform::read_from(&pb, rep.format).as_deref(), Some(&rep.data[..]), "{:?}", rep.format);
        }
        platform::write_to(&pb, &[Rep { format: Format::Text, data: b"foreign".to_vec() }]).unwrap();
        assert_eq!(platform::read_from(&pb, Format::Envelope), None);
        assert_eq!(platform::read_from(&pb, Format::Text).as_deref(), Some(&b"foreign"[..]));
        pb.releaseGlobally();
    }
}
