//! The private clipboard format (#217, plan Task 2.1).
//!
//! A copy puts two private items on the native clipboard next to the public ones:
//! the envelope (`FORMAT_ENVELOPE`, JSON: what was copied, where from, and a hash
//! for every asset it uses) and, when the assets fit under `BLOB_LIMIT`, the blob
//! (`FORMAT_ASSETS`: the assets' bytes and their cached previews). Clipboard
//! content is untrusted, so decoding checks the version, the sizes before any
//! large allocation, each asset's hash, and that each asset's bytes are what its
//! declared type says.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const FORMAT_ENVELOPE: &str = "dev.eigendeck.clip.v1";
pub const FORMAT_ASSETS: &str = "dev.eigendeck.clip-assets.v1";
pub const VERSION: u32 = 1;
/// The largest self-contained copy (assets plus previews) written to the clipboard.
pub const BLOB_LIMIT: usize = 25 * 1024 * 1024;
/// The largest envelope accepted (the JSON of the copied slides or elements).
pub const ENVELOPE_LIMIT: usize = 16 * 1024 * 1024;
const BLOB_MAGIC: &[u8; 8] = b"EDBLOB1\n";
/// Room for the blob's JSON header on top of the data.
const HEADER_LIMIT: usize = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ClipKind {
    Elements,
    Slides,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ClipSource {
    pub deck_token: Option<String>,
    pub path: Option<String>,
    pub paste_identity: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AssetRef {
    pub id: String,
    pub hash: String,
    pub mime: String,
    pub size: u64,
    pub path: Option<String>,
    /// The element that owns this asset (a notebook's private sidecar), if any.
    pub owner: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClipEnvelope {
    pub v: u32,
    pub kind: ClipKind,
    pub payload: Value,
    pub source: ClipSource,
    pub assets: Vec<AssetRef>,
    pub preamble: Option<String>,
    pub has_blob: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preview {
    pub variant: String,
    pub width: i64,
    pub height: i64,
    pub png: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlobAsset {
    pub id: String,
    pub hash: String,
    pub mime: String,
    pub data: Vec<u8>,
    pub previews: Vec<Preview>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ClipBlob {
    pub assets: Vec<BlobAsset>,
}

#[derive(Debug, PartialEq)]
pub enum ClipError {
    /// Made by a newer Eigendeck; this one does not read it.
    Newer(u32),
    Malformed(String),
    TooLarge,
    HashMismatch(String),
    TypeMismatch(String),
}

impl std::fmt::Display for ClipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClipError::Newer(v) => {
                write!(f, "clipboard format {v} is newer than this Eigendeck reads")
            }
            ClipError::Malformed(m) => write!(f, "malformed clipboard data: {m}"),
            ClipError::TooLarge => write!(f, "clipboard data is too large"),
            ClipError::HashMismatch(id) => write!(f, "asset {id} does not match its hash"),
            ClipError::TypeMismatch(id) => write!(f, "asset {id} is not the type it claims"),
        }
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn encode_envelope(env: &ClipEnvelope) -> Vec<u8> {
    serde_json::to_vec(env).expect("an envelope always serializes")
}

pub fn decode_envelope(bytes: &[u8]) -> Result<ClipEnvelope, ClipError> {
    if bytes.len() > ENVELOPE_LIMIT {
        return Err(ClipError::TooLarge);
    }
    // Read the version first, so a newer format is reported rather than misread.
    let raw: Value =
        serde_json::from_slice(bytes).map_err(|e| ClipError::Malformed(e.to_string()))?;
    let v = raw
        .get("v")
        .and_then(Value::as_u64)
        .ok_or_else(|| ClipError::Malformed("no version".into()))?;
    if v > VERSION as u64 {
        return Err(ClipError::Newer(v as u32));
    }
    let env: ClipEnvelope =
        serde_json::from_value(raw).map_err(|e| ClipError::Malformed(e.to_string()))?;
    for a in &env.assets {
        if a.id.is_empty() || a.hash.len() != 64 {
            return Err(ClipError::Malformed(format!("asset reference {:?}", a.id)));
        }
    }
    Ok(env)
}

#[derive(Serialize, Deserialize)]
struct BlobHeader {
    assets: Vec<BlobHeaderAsset>,
}
#[derive(Serialize, Deserialize)]
struct BlobHeaderAsset {
    id: String,
    hash: String,
    mime: String,
    offset: u64,
    len: u64,
    previews: Vec<BlobHeaderPreview>,
}
#[derive(Serialize, Deserialize)]
struct BlobHeaderPreview {
    variant: String,
    width: i64,
    height: i64,
    offset: u64,
    len: u64,
}

/// The blob's total size, to decide before encoding whether it fits.
pub fn blob_size(blob: &ClipBlob) -> usize {
    blob.assets
        .iter()
        .map(|a| a.data.len() + a.previews.iter().map(|p| p.png.len()).sum::<usize>())
        .sum()
}

/// Encode the blob; None when it is over `BLOB_LIMIT` (the copy then carries only
/// the envelope and the public formats).
pub fn encode_blob(blob: &ClipBlob) -> Option<Vec<u8>> {
    if blob_size(blob) > BLOB_LIMIT {
        return None;
    }
    let mut data = Vec::with_capacity(blob_size(blob));
    let mut header = BlobHeader { assets: Vec::new() };
    let put = |bytes: &[u8], data: &mut Vec<u8>| {
        let offset = data.len() as u64;
        data.extend_from_slice(bytes);
        (offset, bytes.len() as u64)
    };
    for a in &blob.assets {
        let (offset, len) = put(&a.data, &mut data);
        let previews = a
            .previews
            .iter()
            .map(|p| {
                let (offset, len) = put(&p.png, &mut data);
                BlobHeaderPreview {
                    variant: p.variant.clone(),
                    width: p.width,
                    height: p.height,
                    offset,
                    len,
                }
            })
            .collect();
        header.assets.push(BlobHeaderAsset {
            id: a.id.clone(),
            hash: a.hash.clone(),
            mime: a.mime.clone(),
            offset,
            len,
            previews,
        });
    }
    let head = serde_json::to_vec(&header).expect("a header always serializes");
    let mut out = Vec::with_capacity(8 + 4 + head.len() + data.len());
    out.extend_from_slice(BLOB_MAGIC);
    out.extend_from_slice(&(head.len() as u32).to_le_bytes());
    out.extend_from_slice(&head);
    out.extend_from_slice(&data);
    Some(out)
}

/// Decode and check a blob against its envelope: every asset must be one the
/// envelope lists, match its hash, and be the type it claims.
pub fn decode_blob(bytes: &[u8], env: &ClipEnvelope) -> Result<ClipBlob, ClipError> {
    if bytes.len() > BLOB_LIMIT + HEADER_LIMIT + 12 {
        return Err(ClipError::TooLarge);
    }
    if bytes.len() < 12 || &bytes[..8] != BLOB_MAGIC {
        return Err(ClipError::Malformed("not an Eigendeck blob".into()));
    }
    let head_len = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    if head_len > HEADER_LIMIT || 12 + head_len > bytes.len() {
        return Err(ClipError::Malformed("blob header length".into()));
    }
    let header: BlobHeader = serde_json::from_slice(&bytes[12..12 + head_len])
        .map_err(|e| ClipError::Malformed(e.to_string()))?;
    let data = &bytes[12 + head_len..];
    let slice = |offset: u64, len: u64| -> Result<&[u8], ClipError> {
        let (o, l) = (offset as usize, len as usize);
        o.checked_add(l)
            .filter(|&end| end <= data.len())
            .map(|end| &data[o..end])
            .ok_or_else(|| ClipError::Malformed("blob offsets".into()))
    };
    let mut out = ClipBlob::default();
    for a in header.assets {
        let listed = env.assets.iter().find(|r| r.id == a.id).ok_or_else(|| {
            ClipError::Malformed(format!("blob asset {} is not in the envelope", a.id))
        })?;
        let bytes = slice(a.offset, a.len)?;
        // Each asset is checked on its own: one that fails is left out, and the
        // paste counts it missing, while the rest still come along.
        let hash = sha256_hex(bytes);
        if hash != a.hash || hash != listed.hash {
            eprintln!(
                "[clip] leaving out asset {}: {}",
                a.id,
                ClipError::HashMismatch(a.id.clone())
            );
            continue;
        }
        if a.mime != listed.mime || !bytes_match_type(&a.mime, bytes) {
            eprintln!(
                "[clip] leaving out asset {}: {}",
                a.id,
                ClipError::TypeMismatch(a.id.clone())
            );
            continue;
        }
        let mut previews = Vec::new();
        for p in a.previews {
            let png = slice(p.offset, p.len)?;
            if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
                continue; // a bad cached preview is rebuilt from the asset
            }
            previews.push(Preview {
                variant: p.variant,
                width: p.width,
                height: p.height,
                png: png.to_vec(),
            });
        }
        out.assets.push(BlobAsset {
            id: a.id,
            hash,
            mime: a.mime,
            data: bytes.to_vec(),
            previews,
        });
    }
    Ok(out)
}

/// Do these bytes look like the declared type? Unknown types other than
/// `application/octet-stream` are refused.
pub fn bytes_match_type(mime: &str, b: &[u8]) -> bool {
    let at = |i: usize, s: &[u8]| b.len() >= i + s.len() && &b[i..i + s.len()] == s;
    let text = || {
        std::str::from_utf8(b)
            .ok()
            .map(|s| s.trim_start_matches('\u{feff}').trim_start())
    };
    let base = mime.split(';').next().unwrap_or("").trim();
    match base {
        "image/png" => at(0, b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => at(0, b"\xff\xd8\xff"),
        "image/gif" => at(0, b"GIF87a") || at(0, b"GIF89a"),
        "image/webp" => at(0, b"RIFF") && at(8, b"WEBP"),
        "image/tiff" => at(0, b"II*\0") || at(0, b"MM\0*"),
        "image/heic" | "image/heif" => at(4, b"ftyp"),
        "image/svg+xml" => text().is_some_and(|s| {
            s.chars()
                .take(8192)
                .collect::<String>()
                .to_ascii_lowercase()
                .contains("<svg")
        }),
        "application/pdf" => at(0, b"%PDF-"),
        "video/mp4" | "video/quicktime" | "video/x-m4v" => {
            at(4, b"ftyp") || at(4, b"moov") || at(4, b"wide") || at(4, b"mdat") || at(4, b"free")
        }
        "video/webm" => at(0, b"\x1a\x45\xdf\xa3"),
        "video/ogg" => at(0, b"OggS"),
        "text/vtt" => text().is_some_and(|s| s.starts_with("WEBVTT")),
        "text/html"
        | "text/plain"
        | "text/css"
        | "text/csv"
        | "text/markdown"
        | "text/javascript"
        | "application/javascript" => text().is_some(),
        "application/json"
        | "application/x-ipynb+json"
        | "application/x-ipynb"
        | "application/x-eigendeck-overlay+json"
        | "application/eigendeck-vars+json" => {
            text().is_some_and(|s| s.starts_with('{') || s.starts_with('['))
        }
        "application/octet-stream" => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage-bytes";

    fn asset(id: &str, mime: &str, data: &[u8]) -> (AssetRef, BlobAsset) {
        let hash = sha256_hex(data);
        (
            AssetRef {
                id: id.into(),
                hash: hash.clone(),
                mime: mime.into(),
                size: data.len() as u64,
                path: None,
                owner: None,
            },
            BlobAsset {
                id: id.into(),
                hash,
                mime: mime.into(),
                data: data.to_vec(),
                previews: vec![],
            },
        )
    }

    fn envelope(refs: Vec<AssetRef>) -> ClipEnvelope {
        ClipEnvelope {
            v: VERSION,
            kind: ClipKind::Elements,
            payload: json!({ "elements": [{ "id": "e1", "type": "image", "assetId": "a1" }] }),
            source: ClipSource {
                deck_token: Some("tok".into()),
                path: Some("/d/a.eigendeck".into()),
                paste_identity: Some("pid".into()),
            },
            assets: refs,
            preamble: Some("\\newcommand{\\R}{\\mathbb{R}}".into()),
            has_blob: true,
        }
    }

    #[test]
    fn envelope_and_blob_round_trip() {
        let (r, mut b) = asset("a1", "image/png", PNG);
        b.previews.push(Preview {
            variant: "_".into(),
            width: 10,
            height: 8,
            png: PNG.to_vec(),
        });
        let env = envelope(vec![r]);
        assert_eq!(decode_envelope(&encode_envelope(&env)).unwrap(), env);
        let blob = ClipBlob { assets: vec![b] };
        assert_eq!(
            decode_blob(&encode_blob(&blob).unwrap(), &env).unwrap(),
            blob
        );
    }

    #[test]
    fn a_newer_version_is_reported_not_misread() {
        let mut v = serde_json::to_value(envelope(vec![])).unwrap();
        v["v"] = json!(VERSION + 1);
        v["kind"] = json!("something-new");
        assert_eq!(
            decode_envelope(v.to_string().as_bytes()),
            Err(ClipError::Newer(VERSION + 1))
        );
    }

    #[test]
    fn malformed_and_oversized_envelopes_are_refused() {
        assert!(matches!(
            decode_envelope(b"{not json"),
            Err(ClipError::Malformed(_))
        ));
        assert!(matches!(
            decode_envelope(br#"{"kind":"elements"}"#),
            Err(ClipError::Malformed(_))
        ));
        let mut bad = serde_json::to_value(envelope(vec![])).unwrap();
        bad["assets"] = json!([{ "id": "a1", "hash": "short", "mime": "image/png", "size": 1 }]);
        assert!(matches!(
            decode_envelope(bad.to_string().as_bytes()),
            Err(ClipError::Malformed(_))
        ));
        assert_eq!(
            decode_envelope(&vec![b' '; ENVELOPE_LIMIT + 1]),
            Err(ClipError::TooLarge)
        );
    }

    #[test]
    fn a_blob_over_the_limit_is_not_written_and_not_read() {
        let (_, mut b) = asset("a1", "image/png", PNG);
        b.data = vec![0; BLOB_LIMIT + 1];
        assert!(encode_blob(&ClipBlob { assets: vec![b] }).is_none());
        let env = envelope(vec![]);
        assert_eq!(
            decode_blob(&vec![0u8; BLOB_LIMIT + HEADER_LIMIT + 13], &env),
            Err(ClipError::TooLarge)
        );
    }

    #[test]
    fn each_blob_asset_must_match_its_hash_and_type_or_is_left_out() {
        let (r0, b0) = asset("a0", "image/png", PNG);
        // Hash: the bytes differ from what the envelope promised.
        let (r1, _) = asset("a1", "image/png", PNG);
        let (_, tampered) = asset("a1", "image/png", b"\x89PNG\r\n\x1a\nother-bytes");
        // Type: bytes that are not a PNG declared as one.
        let (r2, b2) = asset("a2", "image/png", b"<script>alert(1)</script>");
        // A stylesheet the CLI stored with a demo is fine.
        let (r3, b3) = asset("a3", "text/css", b"body { color: red }");
        let env = envelope(vec![r0, r1, r2, r3]);
        let bytes = encode_blob(&ClipBlob {
            assets: vec![b0, tampered, b2, b3],
        })
        .unwrap();
        let kept: Vec<String> = decode_blob(&bytes, &env)
            .unwrap()
            .assets
            .into_iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(kept, ["a0", "a3"]);

        // An asset the envelope does not list makes the whole blob suspect.
        let (_, b) = asset("stray", "image/png", PNG);
        let env = envelope(vec![]);
        assert!(matches!(
            decode_blob(&encode_blob(&ClipBlob { assets: vec![b] }).unwrap(), &env),
            Err(ClipError::Malformed(_))
        ));
    }

    #[test]
    fn truncated_or_foreign_blobs_are_refused() {
        let (r, b) = asset("a1", "image/png", PNG);
        let env = envelope(vec![r]);
        let bytes = encode_blob(&ClipBlob { assets: vec![b] }).unwrap();
        assert!(matches!(
            decode_blob(&bytes[..bytes.len() - 3], &env),
            Err(ClipError::Malformed(_))
        ));
        assert!(matches!(
            decode_blob(b"PK\x03\x04 a zip", &env),
            Err(ClipError::Malformed(_))
        ));
    }

    #[test]
    fn types_are_sniffed_from_the_bytes() {
        let cases: &[(&str, &[u8], bool)] = &[
            ("image/png", PNG, true),
            ("image/jpeg", b"\xff\xd8\xff\xe0rest", true),
            ("image/gif", b"GIF89a....", true),
            ("image/webp", b"RIFF\0\0\0\0WEBPVP8 ", true),
            (
                "image/svg+xml",
                b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
                true,
            ),
            ("image/svg+xml", b"<html>not svg</html>", false),
            ("application/pdf", b"%PDF-1.7\n", true),
            ("video/mp4", b"\0\0\0\x20ftypisom", true),
            ("video/webm", b"\x1a\x45\xdf\xa3....", true),
            ("text/vtt", b"WEBVTT\n\n00:00.000 --> 00:01.000\nhi", true),
            ("application/x-ipynb+json", b"  {\"cells\": []}", true),
            ("application/x-ipynb+json", b"<html>", false),
            ("text/html", b"<!doctype html><p>demo</p>", true),
            ("text/html", b"\xff\xfe\x00bad utf8", false),
            ("image/png", b"GIF89a", false),
            ("application/x-unknown", b"anything", false),
            ("application/octet-stream", b"\x00\x01", true),
        ];
        for (mime, bytes, want) in cases {
            assert_eq!(bytes_match_type(mime, bytes), *want, "{mime}");
        }
    }
}
