//! The assets a copy uses, and bringing them into the deck a paste lands in,
//! without duplicates (#217, plan Task 2.3; spec "Assets without bloat").
//!
//! A copy finds every asset its JSON refers to (`ASSET_KEYS`) plus the private
//! sidecars its elements own (a notebook's overlay), and packs their bytes and
//! cached previews into the clip's blob. A paste then:
//! - into the same deck, reuses an asset whose bytes still match and stores
//!   nothing; if the asset changed since the copy, stores the copied bytes,
//!   de-duplicated by hash;
//! - into another deck, reuses an asset the target already has with the same
//!   bytes, else stores it (under a new id if its id is taken), with its previews;
//! - counts any asset it could not bring over, so the user can be told.
//!
//! Sidecars belong to one element, so they are never de-duplicated against other
//! assets; they keep their owner id, and the paste's copy hook re-owns them.

use crate::clipfmt::{sha256_hex, AssetRef, BlobAsset, ClipBlob, ClipEnvelope, Preview};
use crate::decks::DeckKey;
use crate::storage;
use rusqlite::{params, OptionalExtension};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

/// The keys under which slides and elements refer to assets.
pub const ASSET_KEYS: [&str; 3] = ["assetId", "captionsAssetId", "recordingAssetId"];

/// Every asset id the JSON refers to, anywhere in it.
pub fn asset_ids_in(v: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    fn walk(v: &Value, out: &mut BTreeSet<String>) {
        match v {
            Value::Object(m) => {
                for (k, x) in m {
                    if ASSET_KEYS.contains(&k.as_str()) {
                        if let Some(s) = x.as_str().filter(|s| !s.is_empty()) {
                            out.insert(s.to_string());
                        }
                    }
                    walk(x, out);
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    walk(v, &mut out);
    out
}

/// Replace asset ids by `map` wherever the JSON refers to them.
fn remap(v: &mut Value, map: &HashMap<String, String>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if ASSET_KEYS.contains(&k.as_str()) {
                    if let Some(new) = x.as_str().and_then(|s| map.get(s)) {
                        *x = Value::String(new.clone());
                        continue;
                    }
                }
                remap(x, map);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| remap(x, map)),
        _ => {}
    }
}

struct Row {
    id: String,
    hash: String,
    mime: String,
    path: Option<String>,
    owner: Option<String>,
    data: Vec<u8>,
}

fn current_row(deck: &DeckKey, id: &str) -> Result<Option<Row>, String> {
    storage::with_deck(deck, |c| {
        c.query_row(
            "SELECT asset_id, hash, mime_type, path, owner_element_id, data FROM assets \
             WHERE asset_id = ?1 AND valid_to IS NULL",
            params![id],
            |r| {
                let data: Vec<u8> = r.get(5)?;
                let hash: Option<String> = r.get(1)?;
                Ok(Row {
                    id: r.get(0)?,
                    hash: hash.unwrap_or_else(|| sha256_hex(&data)),
                    mime: r
                        .get::<_, Option<String>>(2)?
                        .unwrap_or_else(|| "application/octet-stream".into()),
                    path: r.get(3)?,
                    owner: r.get(4)?,
                    data,
                })
            },
        )
        .optional()
    })
}

fn sidecars_of(deck: &DeckKey, element_ids: &[String]) -> Result<BTreeSet<String>, String> {
    storage::with_deck(deck, |c| {
        let mut st = c.prepare("SELECT asset_id, owner_element_id FROM assets WHERE valid_to IS NULL AND owner_element_id IS NOT NULL")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = BTreeSet::new();
        for r in rows {
            let (id, owner) = r?;
            if element_ids.contains(&owner) {
                out.insert(id);
            }
        }
        Ok(out)
    })
}

fn previews_of(deck: &DeckKey, id: &str) -> Result<Vec<Preview>, String> {
    storage::with_deck(deck, |c| {
        let mut st =
            c.prepare("SELECT variant, width, height, png FROM asset_cache WHERE source_id = ?1")?;
        let rows = st.query_map(params![id], |r| {
            Ok(Preview {
                variant: r.get(0)?,
                width: r.get(1)?,
                height: r.get(2)?,
                png: r.get(3)?,
            })
        })?;
        rows.collect()
    })
}

/// A shared (not owned) asset in the deck with these bytes, if any.
fn shared_asset_with_hash(deck: &DeckKey, hash: &str) -> Result<Option<String>, String> {
    storage::with_deck(deck, |c| {
        c.query_row(
            "SELECT asset_id FROM assets WHERE hash = ?1 AND valid_to IS NULL AND owner_element_id IS NULL LIMIT 1",
            params![hash],
            |r| r.get(0),
        )
        .optional()
    })
}

/// The assets a copy of `payload` uses (plus the sidecars of `element_ids`), as
/// envelope references and the blob that carries their bytes and previews.
pub fn collect_for_copy(
    deck: &DeckKey,
    payload: &Value,
    element_ids: &[String],
) -> Result<(Vec<AssetRef>, ClipBlob), String> {
    let mut ids = asset_ids_in(payload);
    ids.extend(sidecars_of(deck, element_ids)?);
    let mut refs = Vec::new();
    let mut blob = ClipBlob::default();
    for id in ids {
        let Some(row) = current_row(deck, &id)? else {
            continue;
        };
        refs.push(AssetRef {
            id: row.id.clone(),
            hash: row.hash.clone(),
            mime: row.mime.clone(),
            size: row.data.len() as u64,
            path: row.path.clone(),
            owner: row.owner.clone(),
        });
        blob.assets.push(BlobAsset {
            id: row.id.clone(),
            hash: row.hash,
            mime: row.mime,
            data: row.data,
            previews: previews_of(deck, &row.id)?,
        });
    }
    Ok((refs, blob))
}

#[derive(Debug, PartialEq)]
pub struct ImportResult {
    /// The copied JSON with asset ids changed where the target uses other ids.
    pub payload: Value,
    /// Assets that could not be brought over.
    pub missing: usize,
    /// Assets newly stored in the target.
    pub stored: usize,
}

/// Bring a clip's assets into `target`. `source` is the source deck when it is
/// open in this app and its identity token matches the clip (the caller checks).
pub fn import_for_paste(
    target: &DeckKey,
    env: &ClipEnvelope,
    blob: Option<&ClipBlob>,
    source: Option<&DeckKey>,
    same_deck: bool,
) -> Result<ImportResult, String> {
    let mut map = HashMap::new();
    let (mut missing, mut stored) = (0, 0);
    for r in &env.assets {
        let existing = current_row(target, &r.id)?;
        // Unchanged in this deck (or already brought over): nothing to do.
        if existing
            .as_ref()
            .is_some_and(|e| e.hash == r.hash && e.owner == r.owner)
        {
            continue;
        }
        // The same bytes under another id in the target: point there.
        if r.owner.is_none() {
            if let Some(other) = shared_asset_with_hash(target, &r.hash)? {
                if other != r.id {
                    map.insert(r.id.clone(), other);
                }
                continue;
            }
        }
        // Otherwise store the copied bytes: from the blob, or from the open source deck.
        let from_blob =
            blob.and_then(|b| b.assets.iter().find(|a| a.id == r.id && a.hash == r.hash));
        let from_source = if from_blob.is_none() && !same_deck {
            match source {
                Some(s) => current_row(s, &r.id)?.filter(|row| row.hash == r.hash),
                None => None,
            }
        } else {
            None
        };
        let (data, previews) = match (from_blob, from_source) {
            (Some(b), _) => (b.data.clone(), b.previews.clone()),
            (None, Some(row)) => (
                row.data,
                source
                    .map(|s| previews_of(s, &r.id))
                    .transpose()?
                    .unwrap_or_default(),
            ),
            (None, None) => {
                missing += 1;
                // In another deck the same id may name unrelated bytes (a Save As
                // copy shares ids): point at nothing rather than the wrong image.
                if existing.is_some() && !same_deck {
                    map.insert(r.id.clone(), uuid::Uuid::new_v4().to_string());
                }
                continue;
            }
        };
        // Keep the id unless the target already uses it for something else.
        let id = if existing.is_some() {
            uuid::Uuid::new_v4().to_string()
        } else {
            r.id.clone()
        };
        let path = r.path.clone().unwrap_or_else(|| format!("pasted/{id}"));
        storage::db_store_asset_in(
            target,
            path,
            data,
            r.mime.clone(),
            None,
            None,
            Some(id.clone()),
            None,
            r.owner.clone(),
        )?;
        for p in previews {
            storage::db_put_asset_cache_inner(
                target,
                id.clone(),
                p.variant,
                p.width,
                p.height,
                p.png,
                Some(r.hash.clone()),
            )?;
        }
        stored += 1;
        if id != r.id {
            map.insert(r.id.clone(), id);
        }
    }
    let mut payload = env.payload.clone();
    remap(&mut payload, &map);
    Ok(ImportResult {
        payload,
        missing,
        stored,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipfmt::{ClipKind, ClipSource, VERSION};
    use serde_json::json;

    const PNG_A: &[u8] = b"\x89PNG\r\n\x1a\nAAAA";
    const PNG_B: &[u8] = b"\x89PNG\r\n\x1a\nBBBB";

    fn b64(b: &[u8]) -> String {
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b)
    }

    /// A deck with one image element `i1` on asset `a1` (bytes PNG_A) and a cached preview.
    fn deck(name: &str, assets: &[(&str, &[u8], Option<&str>)]) -> DeckKey {
        let d = DeckKey(format!("deck-clipimport-{name}"));
        storage::open_memory_db(&d).unwrap();
        let assets: Vec<Value> = assets
            .iter()
            .map(|(id, bytes, owner)| json!({ "assetId": id, "mime": "image/png", "path": format!("{id}.png"), "data": b64(bytes), "ownerElementId": owner }))
            .collect();
        storage::db_import_json_in(&d, json!({
            "title": name, "config": {},
            "slides": [{ "id": "s1", "elements": [
                { "id": "i1", "type": "image", "assetId": "a1", "position": { "x": 0, "y": 0, "width": 1, "height": 1 } }
            ] }],
            "assets": assets,
        }).to_string()).unwrap();
        d
    }
    fn count(d: &DeckKey, sql: &str) -> i64 {
        storage::with_deck(d, |c| c.query_row(sql, [], |r| r.get(0))).unwrap()
    }
    fn assets(d: &DeckKey) -> i64 {
        count(d, "SELECT COUNT(*) FROM assets WHERE valid_to IS NULL")
    }
    fn cache(d: &DeckKey) -> i64 {
        count(d, "SELECT COUNT(*) FROM asset_cache")
    }
    fn payload() -> Value {
        json!({ "elements": [{ "id": "i1", "type": "image", "assetId": "a1" }] })
    }
    fn copy_from(d: &DeckKey) -> (ClipEnvelope, ClipBlob) {
        storage::db_put_asset_cache_inner(d, "a1".into(), "_".into(), 4, 4, PNG_A.to_vec(), None)
            .unwrap();
        let (refs, blob) = collect_for_copy(d, &payload(), &["i1".into()]).unwrap();
        (
            ClipEnvelope {
                v: VERSION,
                kind: ClipKind::Elements,
                payload: payload(),
                source: ClipSource::default(),
                assets: refs,
                preamble: None,
                has_blob: true,
            },
            blob,
        )
    }

    #[test]
    fn asset_ids_are_found_under_every_key_and_remapped() {
        let mut v = json!({ "slide": { "elements": [
            { "assetId": "a1" }, { "kind": "file", "assetId": "v1", "captionsAssetId": "c1" }, { "recordingAssetId": "r1" }, { "assetId": "" }
        ] } });
        assert_eq!(
            asset_ids_in(&v).into_iter().collect::<Vec<_>>(),
            ["a1", "c1", "r1", "v1"]
        );
        remap(
            &mut v,
            &HashMap::from([("a1".to_string(), "z9".to_string())]),
        );
        assert_eq!(v["slide"]["elements"][0]["assetId"], "z9");
        assert_eq!(v["slide"]["elements"][1]["assetId"], "v1");
    }

    #[test]
    fn a_same_deck_paste_stores_nothing() {
        let a = deck("same", &[("a1", PNG_A, None)]);
        let (env, blob) = copy_from(&a);
        let (n, c) = (assets(&a), cache(&a));
        let r = import_for_paste(&a, &env, Some(&blob), Some(&a), true).unwrap();
        assert_eq!((r.payload, r.missing, r.stored), (payload(), 0, 0));
        assert_eq!(
            (assets(&a), cache(&a)),
            (n, c),
            "no new asset or cache rows"
        );
    }

    #[test]
    fn a_same_deck_paste_of_an_element_with_a_sidecar_stores_nothing() {
        let a = deck(
            "same-side",
            &[
                ("a1", PNG_A, None),
                ("side", b"{\"overlay\":1}", Some("i1")),
            ],
        );
        let (env, blob) = copy_from(&a);
        let n = assets(&a);
        let r = import_for_paste(&a, &env, Some(&blob), Some(&a), true).unwrap();
        assert_eq!(
            (r.stored, assets(&a)),
            (0, n),
            "the sidecar is already there"
        );
    }

    #[test]
    fn a_same_deck_paste_after_the_asset_changed_stores_the_copied_bytes() {
        let a = deck("changed", &[("a1", PNG_A, None)]);
        let (env, blob) = copy_from(&a);
        storage::db_store_asset_in(
            &a,
            "a1.png".into(),
            PNG_B.to_vec(),
            "image/png".into(),
            None,
            None,
            Some("a1".into()),
            None,
            None,
        )
        .unwrap();
        let r = import_for_paste(&a, &env, Some(&blob), Some(&a), true).unwrap();
        assert_eq!(r.stored, 1);
        let new_id = r.payload["elements"][0]["assetId"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(
            new_id, "a1",
            "a1 now holds other bytes, so the paste gets its own asset"
        );
        assert_eq!(current_row(&a, &new_id).unwrap().unwrap().data, PNG_A);
    }

    #[test]
    fn a_cross_deck_paste_brings_the_asset_once_with_its_preview() {
        let a = deck("src", &[("a1", PNG_A, None)]);
        let b = deck("dst-empty", &[]);
        let (env, blob) = copy_from(&a);
        let r = import_for_paste(&b, &env, Some(&blob), None, false).unwrap();
        assert_eq!((r.payload.clone(), r.missing, r.stored), (payload(), 0, 1));
        assert_eq!((assets(&b), cache(&b)), (1, 1));
        // Pasting again stores nothing more.
        let r2 = import_for_paste(&b, &env, Some(&blob), None, false).unwrap();
        assert_eq!((r2.stored, assets(&b), cache(&b)), (0, 1, 1));
    }

    #[test]
    fn a_cross_deck_paste_reuses_the_same_bytes_under_another_id() {
        let a = deck("src2", &[("a1", PNG_A, None)]);
        let b = deck("dst-has", &[("b9", PNG_A, None)]);
        let (env, blob) = copy_from(&a);
        let r = import_for_paste(&b, &env, Some(&blob), None, false).unwrap();
        assert_eq!(
            (r.stored, r.payload["elements"][0]["assetId"].as_str()),
            (0, Some("b9"))
        );
        assert_eq!(assets(&b), 1);
    }

    #[test]
    fn an_id_the_target_uses_for_other_bytes_gets_a_new_id() {
        let a = deck("src3", &[("a1", PNG_A, None)]);
        let b = deck("dst-collide", &[("a1", PNG_B, None)]);
        let (env, blob) = copy_from(&a);
        let r = import_for_paste(&b, &env, Some(&blob), None, false).unwrap();
        let id = r.payload["elements"][0]["assetId"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(id, "a1");
        assert_eq!(current_row(&b, &id).unwrap().unwrap().data, PNG_A);
        assert_eq!(
            current_row(&b, "a1").unwrap().unwrap().data,
            PNG_B,
            "the target's own a1 is untouched"
        );
    }

    #[test]
    fn without_a_blob_the_open_source_deck_supplies_the_bytes() {
        let a = deck("src4", &[("a1", PNG_A, None)]);
        let b = deck("dst-open", &[]);
        let (env, _) = copy_from(&a);
        let r = import_for_paste(&b, &env, None, Some(&a), false).unwrap();
        assert_eq!((r.stored, r.missing), (1, 0));
        assert_eq!(current_row(&b, "a1").unwrap().unwrap().data, PNG_A);
    }

    #[test]
    fn with_no_source_of_bytes_the_asset_is_counted_missing() {
        let a = deck("src5", &[("a1", PNG_A, None)]);
        let b = deck("dst-none", &[]);
        let (env, _) = copy_from(&a);
        let r = import_for_paste(&b, &env, None, None, false).unwrap();
        assert_eq!((r.stored, r.missing), (0, 1));
        assert_eq!(assets(&b), 0);
    }

    #[test]
    fn a_missing_asset_never_borrows_another_asset_with_its_id() {
        // A Save As copy shares asset ids; here the target's a1 holds other bytes.
        let a = deck("src-borrow", &[("a1", PNG_A, None)]);
        let b = deck("dst-borrow", &[("a1", PNG_B, None)]);
        let (env, _) = copy_from(&a);
        let r = import_for_paste(&b, &env, None, None, false).unwrap();
        assert_eq!(r.missing, 1);
        let id = asset_ids_in(&r.payload).into_iter().next().unwrap();
        assert_ne!(
            id, "a1",
            "the pasted element must not show the target's unrelated a1"
        );
        assert!(current_row(&b, &id).unwrap().is_none());
    }

    #[test]
    fn a_changed_source_deck_does_not_supply_wrong_bytes() {
        let a = deck("src6", &[("a1", PNG_A, None)]);
        let b = deck("dst-changed", &[]);
        let (env, _) = copy_from(&a);
        storage::db_store_asset_in(
            &a,
            "a1.png".into(),
            PNG_B.to_vec(),
            "image/png".into(),
            None,
            None,
            Some("a1".into()),
            None,
            None,
        )
        .unwrap();
        let r = import_for_paste(&b, &env, None, Some(&a), false).unwrap();
        assert_eq!(
            (r.stored, r.missing),
            (0, 1),
            "the source's a1 no longer matches the copy"
        );
    }

    #[test]
    fn an_elements_sidecar_comes_along_and_keeps_its_owner() {
        let a = deck(
            "src7",
            &[
                ("a1", PNG_A, None),
                ("side", b"{\"overlay\":1}", Some("i1")),
            ],
        );
        let b = deck("dst-side", &[("other", b"{\"overlay\":1}", Some("x"))]);
        let (env, blob) = copy_from(&a);
        assert!(env
            .assets
            .iter()
            .any(|r| r.id == "side" && r.owner.as_deref() == Some("i1")));
        import_for_paste(&b, &env, Some(&blob), None, false).unwrap();
        let side = current_row(&b, "side")
            .unwrap()
            .expect("the sidecar is stored, not merged into another element's");
        assert_eq!(side.owner.as_deref(), Some("i1"));
    }
}
