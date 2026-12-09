//! Journal events and ammunition changes are prepared together and committed by SQLCipher.
use crate::{features, vault::Inventory};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

type Result<T> = std::result::Result<T, String>;
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Usage {
    firearm_id: String,
    ammo_id: String,
    rounds: i64,
    expected_quantity: i64,
    expected_transactions: usize,
    #[serde(default)]
    firearm_label: String,
    #[serde(default)]
    ammo_label: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub id: String,
    kind: String,
    date: String,
    #[serde(default)]
    location: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    entries: Vec<Usage>,
    #[serde(default)]
    firearm_id: String,
    #[serde(default)]
    firearm_label: String,
    #[serde(default)]
    service: String,
    #[serde(default)]
    due_date: String,
    #[serde(default)]
    interval: u64,
    #[serde(default)]
    baseline: i64,
    #[serde(default)]
    reverses: String,
    #[serde(default)]
    documents: Vec<features::Document>,
}
fn cat(r: &Value) -> &str {
    r["category"].as_str().unwrap_or("firearms")
}
fn date(s: &str) -> bool {
    if s.len() != 10 || !s.is_ascii() {
        return false;
    }
    let p: Vec<_> = s.split('-').collect();
    if p.len() != 3 || p[0].len() != 4 || p[1].len() != 2 || p[2].len() != 2 {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (
        p[0].parse::<u32>(),
        p[1].parse::<usize>(),
        p[2].parse::<u32>(),
    ) else {
        return false;
    };
    let days = [
        31,
        if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) {
            29
        } else {
            28
        },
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
    (1900..=9999).contains(&y) && (1..=12).contains(&m) && d > 0 && d <= days[m - 1]
}
fn label(r: &Value) -> String {
    format!(
        "{} {}",
        r["make"].as_str().unwrap_or(""),
        r["model"].as_str().unwrap_or("")
    )
}
fn event(r: &Value) -> Result<Request> {
    serde_json::from_value(r["event"].clone()).map_err(|_| "Invalid journal event.".into())
}
fn find<'a>(records: &'a [Value], id: &str, category: &str) -> Result<&'a Value> {
    records
        .iter()
        .find(|r| r["id"] == id && cat(r) == category)
        .ok_or_else(|| "A referenced item no longer exists. Refresh the journal.".into())
}
pub fn usage(records: &[Value], id: &str) -> i64 {
    records
        .iter()
        .filter(|r| cat(r) == "journal")
        .filter_map(|r| event(r).ok())
        .map(|e| {
            let sign = if e.kind == "reversal" { -1 } else { 1 };
            e.entries
                .iter()
                .filter(|u| u.firearm_id == id)
                .map(|u| u.rounds * sign)
                .sum::<i64>()
        })
        .sum()
}
pub fn unchanged(old: &Inventory, next: &Inventory) -> Result<()> {
    // Index by ID: a linear `contains` per event made every save O(events²).
    let a: Vec<_> = old.records.iter().filter(|r| cat(r) == "journal").collect();
    let mut b = std::collections::HashMap::new();
    for r in next.records.iter().filter(|r| cat(r) == "journal") {
        if b.insert(r["id"].as_str().unwrap_or(""), r).is_some() {
            return Err("Duplicate journal event IDs.".into());
        }
    }
    if a.len() != b.len()
        || a.iter()
            .any(|r| b.get(r["id"].as_str().unwrap_or("")) != Some(r))
    {
        return Err(
            "Journal history is immutable. Use the journal to add or reverse an event.".into(),
        );
    }
    Ok(())
}
pub fn validate(inventory: &Inventory) -> Result<()> {
    let mut reversed = HashSet::new();
    for r in &inventory.records {
        if cat(r) != "journal" {
            if r.get("event").is_some() {
                return Err("Events belong to journal records.".into());
            }
            continue;
        }
        let e = event(r)?;
        if r["id"] != e.id
            || e.id.is_empty()
            || e.id.len() > 100
            || !date(&e.date)
            || e.location.len() > 1000
            || e.notes.len() > 10000
            || e.entries.len() > 100
            || e.interval > 1_000_000_000
            || e.baseline < 0
        {
            return Err("Invalid journal fields or limits.".into());
        }
        if e.kind != "reversal" && !e.reverses.is_empty() {
            return Err("Only reversal events may reference an earlier visit.".into());
        }
        let title = match e.kind.as_str() {
            "range" => "Range visit",
            "maintenance" => "Maintenance",
            "reversal" => "Reversal",
            _ => return Err("Invalid journal kind.".into()),
        };
        if r["type"] != title || !e.documents.is_empty() {
            return Err("Invalid journal metadata.".into());
        }
        for u in &e.entries {
            if u.firearm_id.is_empty()
                || u.ammo_id.is_empty()
                || !(1..=1_000_000_000).contains(&u.rounds)
                || u.firearm_label.len() > 4000
                || u.ammo_label.len() > 4000
            {
                return Err("Invalid range usage.".into());
            }
        }
        if e.kind == "maintenance" {
            if !e.entries.is_empty()
                || e.firearm_id.is_empty()
                || ![
                    "Cleaning",
                    "Inspection",
                    "Professional service",
                    "Battery replacement",
                ]
                .contains(&e.service.as_str())
                || (!e.due_date.is_empty() && (!date(&e.due_date) || e.due_date < e.date))
            {
                return Err("Invalid maintenance event.".into());
            }
        } else if e.entries.is_empty() {
            return Err("A range event needs usage entries.".into());
        }
        if e.kind == "reversal" {
            if !reversed.insert(e.reverses.clone()) {
                return Err("A visit can only be reversed once.".into());
            }
            let source = find(&inventory.records, &e.reverses, "journal")?;
            let original = event(source)?;
            if original.kind != "range"
                || serde_json::to_value(&e.entries).unwrap()
                    != serde_json::to_value(&original.entries).unwrap()
            {
                return Err("Invalid reversal reference.".into());
            }
        }
    }
    Ok(())
}
pub fn apply(old: &Inventory, mut request: Request) -> Result<Inventory> {
    if old.records.iter().any(|r| r["id"] == request.id) {
        return Err("This event was already saved. Refresh the journal.".into());
    }
    if !date(&request.date) {
        return Err("Choose a valid date.".into());
    }
    if request.id.is_empty()
        || request.id.len() > 100
        || request.entries.len() > 100
        || request
            .entries
            .iter()
            .any(|u| !(1..=1_000_000_000).contains(&u.rounds))
    {
        return Err("Invalid journal entry limits.".into());
    }
    // New range visits and reversals must not carry maintenance reminder fields: they
    // would otherwise be stored unchecked (e.g. a client-chosen usage baseline). Only
    // enforced for new events so existing vaults keep opening.
    if request.kind != "maintenance"
        && (!request.firearm_id.is_empty()
            || !request.firearm_label.is_empty()
            || !request.service.is_empty()
            || !request.due_date.is_empty()
            || request.interval != 0
            || request.baseline != 0)
    {
        return Err("Maintenance fields belong to maintenance events.".into());
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let docs = std::mem::take(&mut request.documents);
    if request.kind == "reversal" {
        if old
            .records
            .iter()
            .any(|r| cat(r) == "journal" && r["event"]["reverses"] == request.reverses)
        {
            return Err("This visit is already reversed.".into());
        }
        let original = event(find(&old.records, &request.reverses, "journal")?)?;
        if original.kind != "range" {
            return Err("Only range visits can be reversed.".into());
        }
        request.entries = original.entries;
    } else if request.kind == "range" {
        for u in &mut request.entries {
            u.firearm_label = label(find(&old.records, &u.firearm_id, "firearms")?);
            let ammo = find(&old.records, &u.ammo_id, "ammunition")?;
            u.ammo_label = label(ammo);
            if ammo["quantity"]
                .as_str()
                .and_then(|s| s.parse::<i64>().ok())
                != Some(u.expected_quantity)
                || ammo["transactions"].as_array().map_or(0, Vec::len) != u.expected_transactions
            {
                return Err(
                    "An ammunition balance changed. Close and reopen this visit before saving."
                        .into(),
                );
            }
        }
    } else if request.kind == "maintenance" {
        request.firearm_label = label(find(&old.records, &request.firearm_id, "firearms")?);
        request.baseline = usage(&old.records, &request.firearm_id);
    }
    let mut next = old.clone();
    for (i, u) in request.entries.iter().enumerate() {
        let ammo = next
            .records
            .iter_mut()
            .find(|r| r["id"] == u.ammo_id && cat(r) == "ammunition")
            .ok_or("The ammunition lot was removed; this visit cannot be reversed.")?;
        let count = ammo["quantity"]
            .as_str()
            .and_then(|s| s.parse::<i64>().ok())
            .ok_or("Invalid ammunition balance.")?;
        let mut tx=ammo["transactions"].as_array().cloned().unwrap_or_else(||vec![json!({"id":format!("{}-open-{i}",request.id),"kind":"opening","delta":count,"occurredOn":request.date,"note":"Opening balance","createdAt":stamp})]);
        let delta = if request.kind == "reversal" {
            u.rounds
        } else {
            -u.rounds
        };
        let balance = count.checked_add(delta).ok_or("Round count overflow.")?;
        if !(0..=1_000_000_000).contains(&balance) {
            return Err(
                "Not enough ammunition in the selected lot, or balance limit exceeded.".into(),
            );
        }
        tx.push(json!({"id":format!("{}-usage-{i}",request.id),"kind":if delta>0{"purchase"}else{"usage"},"delta":delta,"occurredOn":request.date,"note":format!("Journal {} {}",request.kind,request.id),"createdAt":stamp}));
        ammo["transactions"] = json!(tx);
        ammo["quantity"] = json!(balance.to_string());
    }
    let title = match request.kind.as_str() {
        "range" => "Range visit",
        "maintenance" => "Maintenance",
        "reversal" => "Reversal",
        _ => return Err("Invalid event kind.".into()),
    };
    let mut r = json!({"id":request.id,"category":"journal","make":"Armory","model":title,"type":title,"status":"Archived","createdAt":stamp,"updatedAt":stamp,"event":request});
    if !docs.is_empty() {
        r["documents"] = serde_json::to_value(docs).map_err(|_| "Invalid documents.")?;
    }
    next.records.push(r);
    validate(&next)?;
    Ok(next)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub fn inventory() -> Inventory {
        Inventory {
            records: vec![
                json!({"id":"f1","make":"Example","model":"First","type":"Rifle","status":"Owned"}),
                json!({"id":"f2","make":"Example","model":"Second","type":"Rifle","status":"Owned"}),
                json!({"id":"lot","category":"ammunition","make":"Example","model":"Lot","type":"Rifle","status":"Owned","quantity":"100"}),
            ],
        }
    }
    pub fn request(id: &str) -> Request {
        serde_json::from_value(json!({"id":id,"kind":"range","date":"2026-11-04","entries":[
        {"firearmId":"f1","ammoId":"lot","rounds":20,"expectedQuantity":100,"expectedTransactions":0},
        {"firearmId":"f2","ammoId":"lot","rounds":30,"expectedQuantity":100,"expectedTransactions":0}
    ]})).unwrap()
    }
    #[test]
    fn multi_firearm_usage_reversal_and_duplicate_protection() {
        let old = inventory();
        let next = apply(&old, request("visit")).unwrap();
        let normalized = features::prepare_metadata(&old.records, &next.records).unwrap();
        let next = Inventory {
            records: normalized,
        };
        crate::vault::validate_inventory(&next).unwrap();
        assert_eq!(next.records[2]["quantity"], "50");
        assert_eq!(usage(&next.records, "f1"), 20);
        assert_eq!(usage(&next.records, "f2"), 30);
        assert!(apply(&next, request("visit")).is_err());
        assert!(apply(&next, request("stale")).is_err());
        let reversal: Request = serde_json::from_value(
            json!({"id":"undo","kind":"reversal","date":"2026-11-04","reverses":"visit"}),
        )
        .unwrap();
        let restored = apply(&next, reversal.clone()).unwrap();
        features::prepare_metadata(&next.records, &restored.records).unwrap();
        assert_eq!(restored.records[2]["quantity"], "100");
        assert_eq!(usage(&restored.records, "f1"), 0);
        let mut duplicate = reversal;
        duplicate.id = "undo-again".into();
        assert!(apply(&restored, duplicate).is_err());
        assert!(unchanged(&next, &old).is_err());
        assert!(unchanged(&old, &next).is_err());
        assert!(unchanged(&next, &next).is_ok());
    }
    #[test]
    fn rejects_insufficient_malformed_or_missing_references_without_mutation() {
        let old = inventory();
        let before = serde_json::to_value(&old).unwrap();
        let mut bad = request("bad");
        bad.entries[1].rounds = 90;
        assert!(apply(&old, bad).is_err());
        let mut bad = request("bad");
        bad.entries[0].rounds = i64::MIN;
        assert!(apply(&old, bad).is_err());
        let mut bad = request("bad");
        bad.date = "2026-02-30".into();
        assert!(apply(&old, bad).is_err());
        let mut bad = request("bad");
        bad.entries[0].firearm_id = "missing".into();
        assert!(apply(&old, bad).is_err());
        assert_eq!(serde_json::to_value(&old).unwrap(), before);
    }
    #[test]
    fn maintenance_uses_server_baseline_and_checks_reminders() {
        let old = apply(&inventory(), request("visit")).unwrap();
        let maintenance:Request=serde_json::from_value(json!({"id":"service","kind":"maintenance","date":"2026-11-04","firearmId":"f1","service":"Inspection","interval":200,"baseline":999})).unwrap();
        let next = apply(&old, maintenance).unwrap();
        assert_eq!(next.records.last().unwrap()["event"]["baseline"], 20);
        let mut broken = next.clone();
        broken.records.last_mut().unwrap()["event"]["dueDate"] = json!("2026-11-03");
        assert!(validate(&broken).is_err());
    }
}
