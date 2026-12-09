//! Structured records, assignment history, attachment boundaries, and ammo ledger.
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

pub const MAX_DOCUMENT: usize = 8 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Document {
    pub id: String,
    pub name: String,
    pub media_type: String,
    pub size: u64,
    pub data: String,
    pub added_at: u64,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Transaction {
    id: String,
    kind: String,
    delta: i64,
    occurred_on: String,
    note: String,
    created_at: u64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Assignment {
    firearm_id: String,
    firearm_label: String,
    changed_at: u64,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn category(record: &Value) -> &str {
    record["category"].as_str().unwrap_or("firearms")
}
fn equipment(record: &Value) -> bool {
    ["optics", "accessories"].contains(&category(record))
}
fn list<T: serde::de::DeserializeOwned>(record: &Value, key: &str) -> Result<Vec<T>> {
    match record.get(key) {
        None => Ok(vec![]),
        Some(value) => {
            serde_json::from_value(value.clone()).map_err(|_| format!("Invalid {key} record data."))
        }
    }
}
fn count(record: &Value) -> Result<i64> {
    let n = record["quantity"]
        .as_str()
        .unwrap_or("")
        .parse::<i64>()
        .map_err(|_| "Invalid round count.")?;
    if !(0..=1_000_000_000).contains(&n) {
        return Err("Round count exceeds the supported range.".into());
    }
    Ok(n)
}
fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes
            .iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let year = value[0..4].parse::<u32>().unwrap_or(0);
    let month = value[5..7].parse::<usize>().unwrap_or(0);
    let day = value[8..10].parse::<u32>().unwrap_or(0);
    if !(1900..=9999).contains(&year) || !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    day > 0 && day <= days[month - 1]
}
fn document_type(name: &str) -> Result<&'static str> {
    if name.is_empty()
        || name.len() > 240
        || name == "."
        || name == ".."
        || name
            .chars()
            .any(|c| c.is_control() || "/\\:<>\"|?*".contains(c))
        || (name.ends_with(' ') || name.ends_with('.'))
    {
        return Err(
            "Document names must be plain filenames without paths or control characters.".into(),
        );
    }
    let base = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if ["CON", "PRN", "AUX", "NUL"].contains(&base.as_str())
        || ((base.starts_with("COM") || base.starts_with("LPT"))
            && base.len() == 4
            && base.as_bytes()[3].is_ascii_digit())
    {
        return Err("Choose a document name that is not a Windows device name.".into());
    }
    let extension = Path::new(name)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match extension.as_str() {
        "pdf" => Ok("application/pdf"),
        "png" => Ok("image/png"),
        "jpg" | "jpeg" => Ok("image/jpeg"),
        "txt" => Ok("text/plain"),
        "docx" => Ok("application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
        _ => Err("Choose a PDF, PNG, JPEG, UTF-8 text, or DOCX document.".into()),
    }
}
pub fn document_bytes(document: &Document) -> Result<Zeroizing<Vec<u8>>> {
    if document.id.is_empty()
        || document.id.len() > 100
        || document.added_at == 0
        || document.size == 0
        || document.size > MAX_DOCUMENT as u64
        || document.data.len() > MAX_DOCUMENT.div_ceil(3) * 4
    {
        return Err("Documents must be non-empty and no larger than 8 MB.".into());
    }
    if document_type(&document.name)? != document.media_type {
        return Err("Document type does not match its filename.".into());
    }
    let bytes = Zeroizing::new(
        STANDARD
            .decode(&document.data)
            .map_err(|_| "Invalid document encoding.")?,
    );
    if bytes.len() as u64 != document.size {
        return Err("Document size does not match its contents.".into());
    }
    let valid = match document.media_type.as_str() {
        "application/pdf" => bytes.starts_with(b"%PDF-"),
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "text/plain" => std::str::from_utf8(&bytes).is_ok(),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => {
            bytes.starts_with(b"PK\x03\x04")
        }
        _ => false,
    };
    if !valid {
        return Err("The document contents do not match the selected format.".into());
    }
    Ok(bytes)
}
pub fn read_document(path: &Path) -> Result<Document> {
    let name = path
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or("Invalid document filename.")?
        .to_string();
    let media_type = document_type(&name)?.to_string();
    let file = File::open(path).map_err(|_| "Could not read the selected document.")?;
    let mut bytes = Zeroizing::new(Vec::new());
    file.take(MAX_DOCUMENT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read document.")?;
    if bytes.is_empty() || bytes.len() > MAX_DOCUMENT {
        return Err("Documents must be non-empty and no larger than 8 MB.".into());
    }
    let mut random = [0u8; 18];
    OsRng.fill_bytes(&mut random);
    let document = Document {
        id: URL_SAFE_NO_PAD.encode(random),
        name,
        media_type,
        size: bytes.len() as u64,
        data: STANDARD.encode(&bytes[..]),
        added_at: now(),
    };
    document_bytes(&document)?;
    Ok(document)
}
pub fn find_document(records: &[Value], record_id: &str, document_id: &str) -> Result<Document> {
    let record = records
        .iter()
        .find(|r| r["id"].as_str() == Some(record_id))
        .ok_or("Inventory record not found.")?;
    list::<Document>(record, "documents")?
        .into_iter()
        .find(|d| d.id == document_id)
        .ok_or("Document not found. Save newly attached documents first.".into())
}
pub fn validate(records: &[Value]) -> Result<()> {
    validate_mode(records, true)
}
pub(crate) fn validate_metadata(records: &[Value]) -> Result<()> {
    validate_mode(records, false)
}
fn validate_mode(records: &[Value], content: bool) -> Result<()> {
    let firearms: HashSet<&str> = records
        .iter()
        .filter(|r| category(r) == "firearms")
        .filter_map(|r| r["id"].as_str())
        .collect();
    for record in records {
        let documents = list::<Document>(record, "documents")?;
        if documents.len() > 20 {
            return Err("A record can have up to 20 documents.".into());
        }
        let mut ids = HashSet::new();
        for document in &documents {
            if !ids.insert(&document.id) {
                return Err("Duplicate document IDs.".into());
            }
            if content {
                document_bytes(document)?;
            }
        }
        let link = record["firearmId"].as_str().unwrap_or("");
        let history = list::<Assignment>(record, "assignmentHistory")?;
        if !equipment(record)
            && (record.get("firearmId").is_some() || record.get("assignmentHistory").is_some())
        {
            return Err("Only optics and accessories can be assigned to firearms.".into());
        }
        if !link.is_empty() && !firearms.contains(link) {
            return Err("Assigned firearm does not exist.".into());
        }
        if history.len() > 1000 {
            return Err("Assignment history exceeds 1,000 entries.".into());
        }
        for entry in &history {
            if entry.firearm_id.len() > 1000
                || entry.firearm_label.len() > 4000
                || entry.changed_at == 0
            {
                return Err("Invalid assignment history.".into());
            }
        }
        if !link.is_empty() && history.is_empty() {
            return Err("A firearm assignment needs an assignment history entry.".into());
        }
        if history.last().is_some_and(|last| last.firearm_id != link) {
            return Err("Assignment history does not match the current firearm.".into());
        }
        let transactions = list::<Transaction>(record, "transactions")?;
        if record.get("transactions").is_some() {
            if category(record) != "ammunition"
                || transactions.is_empty()
                || transactions.len() > 2000
            {
                return Err(
                    "Ammo history must contain 1–2,000 transactions on an ammunition record."
                        .into(),
                );
            }
            let mut ids = HashSet::new();
            let mut balance = 0i64;
            for (index, tx) in transactions.iter().enumerate() {
                if tx.id.is_empty()
                    || tx.id.len() > 100
                    || !ids.insert(&tx.id)
                    || !valid_date(&tx.occurred_on)
                    || tx.note.len() > 4000
                    || tx.created_at == 0
                    || tx.delta.unsigned_abs() > 1_000_000_000
                {
                    return Err("Invalid ammunition transaction.".into());
                }
                let valid = match tx.kind.as_str() {
                    "opening" => index == 0 && tx.delta >= 0,
                    "purchase" => index > 0 && tx.delta > 0,
                    "usage" => index > 0 && tx.delta < 0,
                    "adjustment" => index > 0 && tx.delta != 0,
                    _ => false,
                };
                if !valid {
                    return Err("Invalid ammunition transaction type or direction.".into());
                }
                balance = balance
                    .checked_add(tx.delta)
                    .ok_or("Ammunition quantity overflow.")?;
                if !(0..=1_000_000_000).contains(&balance) {
                    return Err(
                        "Ammo transactions cannot produce a negative or excessive balance.".into(),
                    );
                }
            }
            if balance != count(record)? {
                return Err("Ammunition quantity must match the transaction history.".into());
            }
        }
    }
    Ok(())
}
pub fn prepare(old: &[Value], incoming: &[Value]) -> Result<Vec<Value>> {
    prepare_mode(old, incoming, true)
}
pub(crate) fn prepare_metadata(old: &[Value], incoming: &[Value]) -> Result<Vec<Value>> {
    prepare_mode(old, incoming, false)
}
fn prepare_mode(old: &[Value], incoming: &[Value], content: bool) -> Result<Vec<Value>> {
    let old_by_id: HashMap<&str, &Value> = old
        .iter()
        .filter_map(|r| r["id"].as_str().map(|id| (id, r)))
        .collect();
    let firearms: HashMap<String, String> = incoming
        .iter()
        .filter(|r| category(r) == "firearms")
        .filter_map(|r| {
            r["id"].as_str().map(|id| {
                (
                    id.to_string(),
                    format!(
                        "{} {}",
                        r["make"].as_str().unwrap_or(""),
                        r["model"].as_str().unwrap_or("")
                    ),
                )
            })
        })
        .collect();
    let all_ids: HashSet<&str> = incoming.iter().filter_map(|r| r["id"].as_str()).collect();
    let mut normalized = incoming.to_vec();
    for record in &mut normalized {
        let id = record["id"]
            .as_str()
            .ok_or("Record ID is missing.")?
            .to_string();
        let previous = old_by_id.get(id.as_str()).copied();
        if previous.is_some_and(|p| category(p) != category(record)) {
            return Err(
                "Existing item categories cannot be changed. Create a separate record.".into(),
            );
        }
        if equipment(record) {
            if record
                .get("firearmId")
                .is_some_and(|value| !value.is_string())
            {
                return Err("Invalid firearm reference.".into());
            }
            let old_link = previous
                .and_then(|p| p["firearmId"].as_str())
                .unwrap_or("")
                .to_string();
            let mut link = record["firearmId"].as_str().unwrap_or("").to_string();
            let mut removed = false;
            if !link.is_empty() && !firearms.contains_key(&link) {
                if link == old_link && !all_ids.contains(link.as_str()) {
                    link.clear();
                    removed = true;
                } else {
                    return Err("Choose an existing firearm for this assignment.".into());
                }
            }
            let mut history = match previous {
                Some(p) => list::<Assignment>(p, "assignmentHistory")?,
                None => vec![],
            };
            if link != old_link {
                history.push(Assignment {
                    firearm_id: link.clone(),
                    firearm_label: if removed {
                        "Unassigned (firearm removed)".into()
                    } else if link.is_empty() {
                        "Unassigned".into()
                    } else {
                        firearms[&link].clone()
                    },
                    changed_at: now(),
                });
            }
            let obj = record.as_object_mut().ok_or("Invalid inventory record.")?;
            if !link.is_empty() || obj.contains_key("firearmId") {
                obj.insert("firearmId".into(), Value::String(link));
            }
            if !history.is_empty() {
                obj.insert(
                    "assignmentHistory".into(),
                    serde_json::to_value(history)
                        .map_err(|_| "Could not save assignment history.")?,
                );
            } else {
                obj.remove("assignmentHistory");
            }
        }
        if category(record) == "ammunition" {
            if let Some(previous) = previous {
                let old_transactions = list::<Transaction>(previous, "transactions")?;
                let next_transactions = list::<Transaction>(record, "transactions")?;
                if !old_transactions.is_empty() {
                    if next_transactions.len() < old_transactions.len()
                        || next_transactions[..old_transactions.len()] != old_transactions[..]
                    {
                        return Err("Ammo transaction history is append-only. Use a count adjustment to correct a balance.".into());
                    }
                } else if !next_transactions.is_empty() {
                    if next_transactions[0].kind != "opening"
                        || next_transactions[0].delta != count(previous)?
                    {
                        return Err(
                            "The opening balance must preserve the lot's existing round count."
                                .into(),
                        );
                    }
                } else if count(previous)? != count(record)? {
                    return Err("Log an ammunition transaction to change the quantity.".into());
                }
            }
        }
    }
    validate_mode(&normalized, content)?;
    Ok(normalized)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn records() -> Vec<Value> {
        vec![
            json!({"id":"f1","make":"Example","model":"First","type":"Rifle","status":"Owned"}),
            json!({"id":"f2","make":"Example","model":"Second","type":"Rifle","status":"Owned"}),
            json!({"id":"o1","category":"optics","make":"Example","model":"Scope","type":"Rifle scope","status":"Owned"}),
            json!({"id":"a1","category":"ammunition","make":"Example","model":"Lot","type":"Rifle","status":"Owned","quantity":"100"}),
        ]
    }
    fn tx(id: &str, kind: &str, delta: i64) -> Value {
        json!({"id":id,"kind":kind,"delta":delta,"occurredOn":"2026-10-28","note":"","createdAt":1})
    }
    #[test]
    fn links_history_reassignment_and_firearm_removal() {
        let mut next = records();
        next[2]["firearmId"] = json!("f1");
        let first = prepare(&records(), &next).unwrap();
        assert_eq!(
            first[2]["assignmentHistory"][0]["firearmLabel"],
            "Example First"
        );
        let mut next = first.clone();
        next[2]["firearmId"] = json!("f2");
        let second = prepare(&first, &next).unwrap();
        assert_eq!(second[2]["assignmentHistory"].as_array().unwrap().len(), 2);
        let next: Vec<_> = second.iter().filter(|r| r["id"] != "f2").cloned().collect();
        let unlinked = prepare(&second, &next).unwrap();
        let optic = unlinked.iter().find(|r| r["id"] == "o1").unwrap();
        assert_eq!(optic["firearmId"], "");
        assert_eq!(optic["assignmentHistory"].as_array().unwrap().len(), 3);
        let mut bad = records();
        bad[2]["firearmId"] = json!("a1");
        assert!(prepare(&records(), &bad).is_err());
    }
    #[test]
    fn ammo_ledger_preserves_legacy_quantity_and_is_append_only() {
        let old = records();
        let mut next = old.clone();
        next[3]["transactions"] = json!([
            tx("open", "opening", 100),
            tx("buy", "purchase", 50),
            tx("use", "usage", -20)
        ]);
        next[3]["quantity"] = json!("130");
        let saved = prepare(&old, &next).unwrap();
        assert_eq!(saved[3]["quantity"], "130");
        let mut bad = saved.clone();
        bad[3]["transactions"][1]["delta"] = json!(60);
        bad[3]["quantity"] = json!("140");
        assert!(prepare(&saved, &bad).is_err());
        let mut bad = old.clone();
        bad[3]["quantity"] = json!("101");
        assert!(prepare(&old, &bad).is_err());
        let mut bad = old.clone();
        bad[3]["transactions"] = json!([tx("open", "opening", 99)]);
        bad[3]["quantity"] = json!("99");
        assert!(prepare(&old, &bad).is_err());
        let mut bad = saved.clone();
        bad[3]["transactions"]
            .as_array_mut()
            .unwrap()
            .push(tx("too-many", "usage", -200));
        bad[3]["quantity"] = json!("0");
        assert!(validate(&bad).is_err());
        let mut adjusted = saved.clone();
        adjusted[3]["transactions"]
            .as_array_mut()
            .unwrap()
            .push(tx("count", "adjustment", -10));
        adjusted[3]["quantity"] = json!("120");
        assert!(prepare(&saved, &adjusted).is_ok());
    }
    #[test]
    fn documents_reject_paths_size_mismatch_and_wrong_content() {
        let mut document = Document {
            id: "doc1".into(),
            name: "receipt.pdf".into(),
            media_type: "application/pdf".into(),
            size: 9,
            data: STANDARD.encode(b"%PDF-test"),
            added_at: 1,
        };
        assert_eq!(&document_bytes(&document).unwrap()[..], b"%PDF-test");
        document.name = "CON.pdf".into();
        assert!(document_bytes(&document).is_err());
        document.name = "LPT1.txt".into();
        assert!(document_bytes(&document).is_err());
        document.name = "../receipt.pdf".into();
        assert!(document_bytes(&document).is_err());
        document.name = "receipt.pdf".into();
        document.size = 10;
        assert!(document_bytes(&document).is_err());
        document.size = 9;
        document.data = STANDARD.encode(b"not-a-pdf");
        assert!(document_bytes(&document).is_err());
    }
    #[test]
    fn invalid_calendar_dates_and_duplicate_transactions_are_rejected() {
        assert!(valid_date("2024-02-29"));
        assert!(!valid_date("2026-02-29"));
        assert!(!valid_date("2026-13-01"));
        assert!(!valid_date("invalid"));
        let mut bad = records();
        bad[3]["transactions"] = json!([tx("same", "opening", 100), tx("same", "usage", -1)]);
        bad[3]["quantity"] = json!("99");
        assert!(validate(&bad).is_err());
    }
}
