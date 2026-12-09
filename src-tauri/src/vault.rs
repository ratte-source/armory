use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use argon2::{Algorithm, Argon2, Params, Version};
use atomic_write_file::AtomicWriteFile;
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, String>;
const MAX_PLAIN: usize = 256 * 1024 * 1024;
// A 256 MiB plaintext snapshot expands to about 342 MiB after encryption/base64.
const MAX_FILE: u64 = 384 * 1024 * 1024;
pub const IDLE_LIMIT: Duration = Duration::from_secs(300);
const AUTH_ERROR: &str =
    "Unable to unlock. Check your credential, or try a known-good backup if the file is damaged.";
pub(crate) const KDF: &str = "argon2id-v19-m65536-t3-p1";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sealed {
    nonce: String,
    ciphertext: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub(crate) format: String,
    pub(crate) version: u32,
    pub(crate) vault_id: String,
    pub(crate) kdf: String,
    pub(crate) salt: String,
    pub(crate) password_key: Sealed,
    pub(crate) recovery_key: Sealed,
    pub(crate) contents: Sealed,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Inventory {
    pub records: Vec<Value>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Created {
    pub inventory: Inventory,
    pub recovery_key: String,
}
struct Session {
    key: Zeroizing<[u8; 32]>,
    envelope: Envelope,
    last_active: Instant,
}
pub struct Vault {
    pub path: PathBuf,
    session: Option<Session>,
    pending_lock: bool,
}

pub(crate) fn random<const N: usize>() -> [u8; N] {
    let mut out = [0; N];
    OsRng.fill_bytes(&mut out);
    out
}
pub(crate) fn derive(password: &str, salt: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    let params =
        Params::new(65536, 3, 1, Some(32)).map_err(|_| "Invalid encryption parameters.")?;
    let mut key = Zeroizing::new([0; 32]);
    let mut memory = Zeroizing::new(vec![argon2::Block::default(); params.block_count()]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(password.as_bytes(), salt, key.as_mut(), &mut memory[..])
        .map_err(|_| "Key derivation failed.")?;
    Ok(key)
}
pub(crate) fn password_ok(password: &str) -> Result<()> {
    if password.chars().count() < 16 || password.len() > 4096 {
        return Err("Use a passphrase of at least 16 characters (maximum 4096 bytes).".into());
    }
    Ok(())
}
pub(crate) fn aad(id: &str, role: &str) -> String {
    format!("armory:v1:{KDF}:{id}:{role}")
}
pub(crate) fn seal(key: &[u8; 32], plaintext: &[u8], context: &str) -> Result<Sealed> {
    let nonce = random::<12>();
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "Encryption failed.")?;
    let encrypted = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad: context.as_bytes(),
            },
        )
        .map_err(|_| "Encryption failed.")?;
    Ok(Sealed {
        nonce: STANDARD.encode(nonce),
        ciphertext: STANDARD.encode(encrypted),
    })
}
pub(crate) fn open(key: &[u8; 32], sealed: &Sealed, context: &str) -> Result<Zeroizing<Vec<u8>>> {
    let nonce = STANDARD.decode(&sealed.nonce).map_err(|_| AUTH_ERROR)?;
    if nonce.len() != 12 {
        return Err(AUTH_ERROR.into());
    }
    let ciphertext = STANDARD
        .decode(&sealed.ciphertext)
        .map_err(|_| AUTH_ERROR)?;
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| AUTH_ERROR)?;
    cipher
        .decrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &ciphertext,
                aad: context.as_bytes(),
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| AUTH_ERROR.into())
}
pub(crate) fn decode_key(bytes: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    let key: [u8; 32] = bytes.try_into().map_err(|_| AUTH_ERROR)?;
    Ok(Zeroizing::new(key))
}
pub(crate) fn parse_recovery(input: &str) -> Result<Zeroizing<[u8; 32]>> {
    let text = input.trim().strip_prefix("ARMORY-").ok_or(AUTH_ERROR)?;
    let bytes = Zeroizing::new(URL_SAFE_NO_PAD.decode(text).map_err(|_| AUTH_ERROR)?);
    decode_key(&bytes)
}
fn validate_envelope(e: &Envelope) -> Result<()> {
    if e.format != "armory-vault" || e.version != 1 || e.kdf != KDF {
        return Err("Unsupported vault format or encryption settings.".into());
    }
    if STANDARD.decode(&e.vault_id).map_err(|_| AUTH_ERROR)?.len() != 16
        || STANDARD.decode(&e.salt).map_err(|_| AUTH_ERROR)?.len() != 16
    {
        return Err(AUTH_ERROR.into());
    }
    for sealed in [&e.password_key, &e.recovery_key] {
        if sealed.ciphertext.len() != 64 {
            return Err(AUTH_ERROR.into());
        }
    }
    Ok(())
}
pub fn validate_inventory(inventory: &Inventory) -> Result<()> {
    validate_fields(inventory)?;
    crate::journal::validate(inventory)?;
    crate::features::validate(&inventory.records)
}
pub(crate) fn validate_fields(inventory: &Inventory) -> Result<()> {
    let mut ids = HashSet::new();
    const FIELDS: &[&str] = &[
        "event",
        "documents",
        "transactions",
        "firearmId",
        "assignmentHistory",
        "category",
        "quantity",
        "roundsPerBox",
        "lotNumber",
        "bulletWeight",
        "projectile",
        "casing",
        "magnification",
        "objectiveDiameter",
        "reticle",
        "focalPlane",
        "mountInterface",
        "batteryType",
        "mountedOn",
        "compatibleWith",
        "id",
        "make",
        "model",
        "manufacturer",
        "importer",
        "serial",
        "nickname",
        "type",
        "action",
        "caliber",
        "additionalCalibers",
        "country",
        "year",
        "barrel",
        "length",
        "weight",
        "capacity",
        "finish",
        "material",
        "handedness",
        "status",
        "location",
        "condition",
        "acquired",
        "source",
        "price",
        "fees",
        "value",
        "valuationDate",
        "insurance",
        "optics",
        "accessories",
        "tags",
        "notes",
        "photo",
        "createdAt",
        "updatedAt",
    ];
    for record in &inventory.records {
        let obj = record.as_object().ok_or("Invalid inventory record.")?;
        for (key, value) in obj {
            if !FIELDS.contains(&key.as_str()) {
                return Err("Unknown record field. Use an Armory backup.".into());
            }
            if ["event", "documents", "transactions", "assignmentHistory"].contains(&key.as_str()) {
                continue;
            }
            if key == "createdAt" || key == "updatedAt" {
                if value.as_u64().is_none() {
                    return Err("Invalid record date.".into());
                }
            } else {
                let text = value.as_str().ok_or("Invalid record field.")?;
                let limit = if key == "photo" {
                    6 * 1024 * 1024
                } else if key == "notes" {
                    10000
                } else {
                    1000
                };
                if text.len() > limit {
                    return Err("A record field exceeds the supported size.".into());
                }
            }
        }
        for key in ["id", "make", "model"] {
            if record[key].as_str().unwrap_or("").trim().is_empty() {
                return Err(
                    "Every record needs an ID, brand / make, and model / item name.".into(),
                );
            }
        }
        if !ids.insert(record["id"].as_str().unwrap()) {
            return Err("Duplicate record IDs in inventory.".into());
        }
        if !["Owned", "Loaned", "Sold", "Archived"]
            .contains(&record["status"].as_str().unwrap_or(""))
        {
            return Err("Invalid inventory status.".into());
        }
        let category = match obj.get("category") {
            None => "firearms",
            Some(value) => value.as_str().ok_or("Invalid item category.")?,
        };
        let allowed_types: &[&str] = match category {
            "journal" => &["Range visit", "Maintenance", "Reversal"],
            "firearms" => &["Handgun", "Rifle", "Shotgun", "Other"],
            "ammunition" => &["Handgun", "Rifle", "Shotgun", "Rimfire", "Other"],
            "optics" => &[
                "Rifle scope",
                "Red dot",
                "Holographic sight",
                "Prism sight",
                "Magnifier",
                "Spotting scope",
                "Binoculars",
                "Other",
            ],
            "accessories" => &[
                "Magazine",
                "Mount / rail",
                "Handguard",
                "Stock / brace",
                "Grip",
                "Bipod / rest",
                "Light",
                "Sling",
                "Case / storage",
                "Cleaning gear",
                "Other",
            ],
            _ => return Err("Invalid item category.".into()),
        };
        if !allowed_types.contains(&record["type"].as_str().unwrap_or("")) {
            return Err("Invalid item type for this category.".into());
        }
        if ["ammunition", "accessories"].contains(&category)
            && record["quantity"].as_str().unwrap_or("").is_empty()
        {
            return Err("Enter a quantity for ammunition or accessories.".into());
        }
        for field in ["quantity", "roundsPerBox"] {
            if let Some(text) = record[field].as_str().filter(|text| !text.is_empty()) {
                let count = text
                    .parse::<u64>()
                    .map_err(|_| "Quantities must be non-negative whole numbers.")?;
                if count > 1_000_000_000 {
                    return Err("Quantity exceeds the supported limit.".into());
                }
            }
        }
        for field in ["bulletWeight", "objectiveDiameter"] {
            if let Some(text) = record[field].as_str().filter(|text| !text.is_empty()) {
                let number = text
                    .parse::<f64>()
                    .map_err(|_| "Invalid numeric specification.")?;
                if !number.is_finite() || number < 0.0 {
                    return Err("Specifications must be finite non-negative numbers.".into());
                }
            }
        }
        if let Some(photo) = record["photo"].as_str().filter(|p| !p.is_empty()) {
            let data = [
                "data:image/jpeg;base64,",
                "data:image/png;base64,",
                "data:image/webp;base64,",
            ]
            .iter()
            .find_map(|prefix| photo.strip_prefix(prefix))
            .ok_or("Invalid image format.")?;
            if STANDARD
                .decode(data)
                .map_err(|_| "Invalid photo data.")?
                .len()
                > 4 * 1024 * 1024
            {
                return Err("Photos must be under 4 MB.".into());
            }
        }
    }
    Ok(())
}
fn validate_plain_size(size: usize) -> Result<()> {
    if size > MAX_PLAIN {
        return Err("Vault exceeds the 256 MB inventory limit.".into());
    }
    Ok(())
}
fn encode_inventory(inventory: &Inventory) -> Result<Zeroizing<Vec<u8>>> {
    validate_inventory(inventory)?;
    let bytes =
        Zeroizing::new(serde_json::to_vec(inventory).map_err(|_| "Could not encode inventory.")?);
    validate_plain_size(bytes.len())?;
    Ok(bytes)
}
fn inventory_from(e: &Envelope, key: &[u8; 32]) -> Result<Inventory> {
    let bytes = open(key, &e.contents, &aad(&e.vault_id, "contents"))?;
    validate_plain_size(bytes.len())?;
    let inventory: Inventory =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid encrypted inventory.")?;
    validate_inventory(&inventory)?;
    Ok(inventory)
}
pub(crate) fn read_envelope(path: &Path) -> Result<Envelope> {
    let file = fs::File::open(path).map_err(|_| "Could not open the vault or backup file.")?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read vault.")?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("Vault or backup file is too large.".into());
    }
    let envelope =
        serde_json::from_slice(&bytes).map_err(|_| "Not a valid Armory encrypted vault.")?;
    validate_envelope(&envelope)?;
    Ok(envelope)
}
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = AtomicWriteFile::options()
        .open(path)
        .map_err(|_| "Could not write vault. Check disk space and folder access.")?;
    file.write_all(bytes)
        .map_err(|_| "Could not write vault. Existing data was preserved.")?;
    file.commit()
        .map_err(|_| "Could not commit vault. Check the vault before retrying.".to_string())
}
fn write_envelope(path: &Path, e: &Envelope, previous: bool) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| "Could not create vault directory.")?
    }
    let bytes = serde_json::to_vec(e).map_err(|_| "Could not encode encrypted vault.")?;
    if previous && path.exists() {
        let old = fs::read(path).map_err(|_| "Could not preserve the previous vault.")?;
        atomic_write(&path.with_extension("previous"), &old)?
    }
    atomic_write(path, &bytes)
}

impl Vault {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            session: None,
            pending_lock: false,
        }
    }
    pub fn exists(&self) -> bool {
        self.path.exists()
    }
    pub fn take_lock_notification(&mut self) -> bool {
        std::mem::take(&mut self.pending_lock)
    }
    pub fn unlocked(&mut self) -> bool {
        self.expire();
        self.session.is_some()
    }
    pub fn lock(&mut self) {
        if self.session.is_some() {
            self.pending_lock = true
        }
        self.session = None
    }
    pub fn expire(&mut self) -> bool {
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.last_active.elapsed() >= IDLE_LIMIT)
        {
            self.lock();
            true
        } else {
            false
        }
    }
    pub fn touch(&mut self) -> Result<()> {
        self.expire();
        let s = self.session.as_mut().ok_or("Vault is locked.")?;
        s.last_active = Instant::now();
        Ok(())
    }
    pub fn create(&mut self, password: &str) -> Result<Created> {
        if self.exists() {
            return Err("A vault already exists. Unlock or restore it instead.".into());
        }
        password_ok(password)?;
        let key = Zeroizing::new(random::<32>());
        let recovery = Zeroizing::new(random::<32>());
        let salt = random::<16>();
        let vault_id = STANDARD.encode(random::<16>());
        let derived = derive(password, &salt)?;
        let inventory = Inventory { records: vec![] };
        let plain = encode_inventory(&inventory)?;
        let e = Envelope {
            format: "armory-vault".into(),
            version: 1,
            vault_id: vault_id.clone(),
            kdf: KDF.into(),
            salt: STANDARD.encode(salt),
            password_key: seal(&derived, &key[..], &aad(&vault_id, "password"))?,
            recovery_key: seal(&recovery, &key[..], &aad(&vault_id, "recovery"))?,
            contents: seal(&key, &plain, &aad(&vault_id, "contents"))?,
        };
        write_envelope(&self.path, &e, false)?;
        self.pending_lock = false;
        self.session = Some(Session {
            key,
            envelope: e,
            last_active: Instant::now(),
        });
        Ok(Created {
            inventory,
            recovery_key: format!("ARMORY-{}", URL_SAFE_NO_PAD.encode(&recovery[..])),
        })
    }
    pub fn unlock(&mut self, password: &str) -> Result<Inventory> {
        self.lock();
        if password.len() > 4096 {
            return Err(AUTH_ERROR.into());
        }
        let e = read_envelope(&self.path)?;
        let salt = STANDARD.decode(&e.salt).map_err(|_| AUTH_ERROR)?;
        let derived = derive(password, &salt)?;
        let bytes = open(&derived, &e.password_key, &aad(&e.vault_id, "password"))?;
        let key = decode_key(&bytes)?;
        let inventory = inventory_from(&e, &key)?;
        self.pending_lock = false;
        self.session = Some(Session {
            key,
            envelope: e,
            last_active: Instant::now(),
        });
        Ok(inventory)
    }
    pub fn save(&mut self, inventory: &Inventory) -> Result<Inventory> {
        self.expire();
        let session = self.session.as_mut().ok_or("Vault is locked.")?;
        let previous = inventory_from(&session.envelope, &session.key)?;
        let normalized = Inventory {
            records: crate::features::prepare(&previous.records, &inventory.records)?,
        };
        let plain = encode_inventory(&normalized)?;
        let mut next = session.envelope.clone();
        next.contents = seal(&session.key, &plain, &aad(&next.vault_id, "contents"))?;
        write_envelope(&self.path, &next, true)?;
        session.envelope = next;
        session.last_active = Instant::now();
        Ok(normalized)
    }

    pub fn document(
        &mut self,
        record_id: &str,
        document_id: &str,
    ) -> Result<crate::features::Document> {
        self.expire();
        let session = self
            .session
            .as_ref()
            .ok_or("Unlock the vault before accessing documents.")?;
        let inventory = inventory_from(&session.envelope, &session.key)?;
        crate::features::find_document(&inventory.records, record_id, document_id)
    }
    pub fn export_document(
        &mut self,
        record_id: &str,
        document_id: &str,
        path: &Path,
    ) -> Result<()> {
        let document = self.document(record_id, document_id)?;
        let extension = |p: &Path| {
            p.extension()
                .and_then(|x| x.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
        };
        if extension(path) != extension(Path::new(&document.name))
            || path == self.path
            || path == self.path.with_extension("previous")
        {
            return Err(
                "Choose a separate document file with the original document's extension.".into(),
            );
        }
        let bytes = crate::features::document_bytes(&document)?;
        atomic_write(path, &bytes)
            .map_err(|_| "Could not export document. Check file permissions and disk space.".into())
    }

    pub fn recover(&mut self, recovery: &str, password: &str) -> Result<Inventory> {
        self.lock();
        password_ok(password)?;
        let mut e = read_envelope(&self.path)?;
        let recovery = parse_recovery(recovery)?;
        let bytes = open(&recovery, &e.recovery_key, &aad(&e.vault_id, "recovery"))?;
        let key = decode_key(&bytes)?;
        let inventory = inventory_from(&e, &key)?;
        Self::rewrap(&mut e, &key, password)?;
        write_envelope(&self.path, &e, true)?;
        self.pending_lock = false;
        self.session = Some(Session {
            key,
            envelope: e,
            last_active: Instant::now(),
        });
        Ok(inventory)
    }
    fn rewrap(e: &mut Envelope, key: &[u8; 32], password: &str) -> Result<()> {
        password_ok(password)?;
        let salt = random::<16>();
        let derived = derive(password, &salt)?;
        e.salt = STANDARD.encode(salt);
        e.password_key = seal(&derived, key, &aad(&e.vault_id, "password"))?;
        Ok(())
    }
    pub fn change_password(&mut self, old: &str, new: &str) -> Result<()> {
        self.expire();
        password_ok(new)?;
        if old.len() > 4096 {
            return Err(AUTH_ERROR.into());
        }
        let session = self.session.as_mut().ok_or("Vault is locked.")?;
        let mut next = session.envelope.clone();
        let salt = STANDARD.decode(&next.salt).map_err(|_| AUTH_ERROR)?;
        let derived = derive(old, &salt)?;
        open(
            &derived,
            &next.password_key,
            &aad(&next.vault_id, "password"),
        )?;
        Self::rewrap(&mut next, &session.key, new)?;
        write_envelope(&self.path, &next, true)?;
        session.envelope = next;
        Ok(())
    }
    pub fn export(&mut self, path: &Path) -> Result<()> {
        self.expire();
        let s = self
            .session
            .as_ref()
            .ok_or("Unlock the vault before exporting.")?;
        if path == self.path || path == self.path.with_extension("previous") {
            return Err("Choose a separate backup location.".into());
        }
        inventory_from(&s.envelope, &s.key)?;
        write_envelope(path, &s.envelope, false)
    }
    pub fn restore(
        &mut self,
        path: &Path,
        credential: &str,
        recovery_mode: bool,
        new_password: &str,
    ) -> Result<Inventory> {
        self.lock();
        let mut e = read_envelope(path)?;
        let key = if recovery_mode {
            password_ok(new_password)?;
            let recovery = parse_recovery(credential)?;
            let bytes = open(&recovery, &e.recovery_key, &aad(&e.vault_id, "recovery"))?;
            decode_key(&bytes)?
        } else {
            if credential.len() > 4096 {
                return Err(AUTH_ERROR.into());
            }
            let salt = STANDARD.decode(&e.salt).map_err(|_| AUTH_ERROR)?;
            let derived = derive(credential, &salt)?;
            let bytes = open(&derived, &e.password_key, &aad(&e.vault_id, "password"))?;
            decode_key(&bytes)?
        };
        let inventory = inventory_from(&e, &key)?;
        if recovery_mode {
            Self::rewrap(&mut e, &key, new_password)?
        }
        write_envelope(&self.path, &e, true)?;
        self.pending_lock = false;
        self.session = Some(Session {
            key,
            envelope: e,
            last_active: Instant::now(),
        });
        Ok(inventory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PASS: &str = "a unique testing passphrase";
    fn sample() -> Inventory {
        Inventory {
            records: vec![
                serde_json::json!({"id":"test-1","make":"Example","model":"Test","serial":"00123","status":"Owned","type":"Rifle","photo":"data:image/png;base64,aGVsbG8=","createdAt":1,"updatedAt":2}),
            ],
        }
    }
    #[test]
    fn encryption_persistence_lock_and_tamper() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.armory");
        let mut v = Vault::new(path.clone());
        v.create(PASS).unwrap();
        v.save(&sample()).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("00123"));
        assert!(!raw.contains("Example"));
        assert!(!raw.contains("aGVsbG8="));
        assert!(!raw.contains(PASS));
        v.lock();
        assert!(v.save(&sample()).is_err());
        assert!(v.unlock("wrong").is_err());
        assert!(!v.unlocked());
        assert_eq!(v.unlock(PASS).unwrap().records[0]["serial"], "00123");
        let mut e = read_envelope(&path).unwrap();
        let mut tampered = STANDARD.decode(&e.contents.ciphertext).unwrap();
        tampered[0] ^= 1;
        e.contents.ciphertext = STANDARD.encode(tampered);
        write_envelope(&path, &e, false).unwrap();
        assert!(v.unlock(PASS).is_err());
        assert!(!v.unlocked());
    }
    #[test]
    fn recovery_change_password_and_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.armory");
        let backup = dir.path().join("backup.armory");
        let mut v = Vault::new(path.clone());
        let created = v.create(PASS).unwrap();
        v.save(&sample()).unwrap();
        v.export(&backup).unwrap();
        assert!(v
            .change_password("wrong", "another unique passphrase")
            .is_err());
        v.change_password(PASS, "another unique passphrase")
            .unwrap();
        v.lock();
        assert!(v.unlock(PASS).is_err());
        assert!(v.unlock("another unique passphrase").is_ok());
        v.lock();
        assert!(v
            .recover("ARMORY-invalid", "third unique passphrase")
            .is_err());
        assert!(v
            .recover(&created.recovery_key, "third unique passphrase")
            .is_ok());
        v.lock();
        assert!(v.unlock("third unique passphrase").is_ok());
        let before = fs::read(&path).unwrap();
        assert!(v.restore(&backup, "wrong", false, "").is_err());
        assert_eq!(before, fs::read(&path).unwrap());
        assert_eq!(
            v.restore(&backup, PASS, false, "").unwrap().records[0]["serial"],
            "00123"
        );
        let mut fresh = Vault::new(dir.path().join("restored.armory"));
        assert_eq!(
            fresh
                .restore(
                    &backup,
                    &created.recovery_key,
                    true,
                    "recovered backup passphrase"
                )
                .unwrap()
                .records
                .len(),
            1
        );
        fresh.lock();
        assert!(fresh.unlock("recovered backup passphrase").is_ok());
        assert!(path.with_extension("previous").exists());
    }
    #[test]
    fn rejects_duplicates_and_invalid_fields() {
        let mut inventory = sample();
        inventory.records.push(inventory.records[0].clone());
        assert!(validate_inventory(&inventory).is_err());
        let mut inventory = sample();
        inventory.records[0]["photo"] = Value::String("javascript:alert(1)".into());
        assert!(validate_inventory(&inventory).is_err());
    }
    #[test]
    fn failed_save_preserves_file_and_creation_cannot_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.armory");
        let mut v = Vault::new(path.clone());
        v.create(PASS).unwrap();
        v.save(&sample()).unwrap();
        let old = fs::read(&path).unwrap();
        let mut bad = sample();
        bad.records[0]["make"] = Value::String("".into());
        assert!(v.save(&bad).is_err());
        assert_eq!(old, fs::read(&path).unwrap());
        assert!(v.create(PASS).is_err());
        assert_eq!(old, fs::read(&path).unwrap());
    }
    #[test]
    fn idle_expiration_drops_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::new(dir.path().join("vault.armory"));
        v.create(PASS).unwrap();
        v.session.as_mut().unwrap().last_active = Instant::now() - IDLE_LIMIT;
        assert!(v.expire());
        assert!(!v.unlocked());
        assert!(v.touch().is_err());
    }
    #[test]
    fn uncommitted_atomic_write_preserves_original() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("atomic");
        fs::write(&path, b"original ciphertext").unwrap();
        {
            let mut write = AtomicWriteFile::options().open(&path).unwrap();
            write.write_all(b"incomplete ciphertext").unwrap();
        }
        assert_eq!(fs::read(&path).unwrap(), b"original ciphertext");
    }
    #[test]
    fn nonces_are_fresh_and_context_is_authenticated() {
        let key = random::<32>();
        let first = seal(&key, b"private inventory", &aad("id", "contents")).unwrap();
        let second = seal(&key, b"private inventory", &aad("id", "contents")).unwrap();
        assert_ne!(first.nonce, second.nonce);
        assert_ne!(first.ciphertext, second.ciphertext);
        assert!(open(&key, &first, &aad("id", "password")).is_err());
        assert!(open(&key, &first, &aad("other-id", "contents")).is_err());
        assert_eq!(
            &open(&key, &first, &aad("id", "contents")).unwrap()[..],
            b"private inventory"
        );
    }
    #[test]
    fn filesystem_failure_preserves_current_vault() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.armory");
        let mut v = Vault::new(path.clone());
        v.create(PASS).unwrap();
        let before = fs::read(&path).unwrap();
        fs::create_dir(path.with_extension("previous")).unwrap();
        assert!(v.save(&sample()).is_err());
        assert_eq!(before, fs::read(&path).unwrap());
        v.lock();
        assert_eq!(v.unlock(PASS).unwrap().records.len(), 0);
    }
}

#[cfg(test)]
mod category_tests {
    use super::*;
    fn mixed() -> Inventory {
        Inventory {
            records: vec![
                serde_json::json!({"id":"legacy","make":"Example","model":"Legacy","type":"Rifle","status":"Owned","serial":"00123"}),
                serde_json::json!({"id":"ammo","category":"ammunition","make":"Example","model":"Target load","type":"Rimfire","status":"Owned","quantity":"500","caliber":".22 LR","lotNumber":"LOT-001","bulletWeight":"40","roundsPerBox":"50"}),
                serde_json::json!({"id":"optic","category":"optics","make":"Example","model":"Scope","type":"Rifle scope","status":"Owned","serial":"00042","magnification":"1–6×","reticle":"Example reticle","objectiveDiameter":"24","mountInterface":"Example mount"}),
                serde_json::json!({"id":"gear","category":"accessories","make":"Example","model":"Magazine","type":"Magazine","status":"Owned","quantity":"3","compatibleWith":"Example platform"}),
            ],
        }
    }
    #[test]
    fn categories_round_trip_with_legacy_records_and_backup() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::new(dir.path().join("vault.armory"));
        let pass = "category testing unique passphrase";
        vault.create(pass).unwrap();
        let inventory = mixed();
        vault.save(&inventory).unwrap();
        let backup = dir.path().join("backup.armory");
        vault.export(&backup).unwrap();
        vault.lock();
        assert_eq!(vault.unlock(pass).unwrap().records, inventory.records);
        let mut restored = Vault::new(dir.path().join("restored.armory"));
        assert_eq!(
            restored.restore(&backup, pass, false, "").unwrap().records,
            inventory.records
        );
    }
    #[test]
    fn rejects_wrong_category_types_and_invalid_quantities() {
        let valid = mixed();
        assert!(validate_inventory(&valid).is_ok());
        for bad in ["unknown", "", "Firearms"] {
            let mut data = valid.clone();
            data.records[1]["category"] = Value::String(bad.into());
            assert!(validate_inventory(&data).is_err());
        }
        let mut data = valid.clone();
        data.records[2]["type"] = Value::String("Rifle".into());
        assert!(validate_inventory(&data).is_err());
        for bad in ["-1", "1.5", "NaN", "", "1000000001"] {
            let mut data = valid.clone();
            data.records[1]["quantity"] = Value::String(bad.into());
            assert!(validate_inventory(&data).is_err());
        }
        let mut data = valid.clone();
        data.records[1]["quantity"] = Value::String("0".into());
        assert!(validate_inventory(&data).is_ok());
        let mut data = valid.clone();
        data.records[3]["id"] = Value::String("ammo".into());
        assert!(validate_inventory(&data).is_err());
        let mut data = valid;
        data.records[2]["objectiveDiameter"] = Value::String("NaN".into());
        assert!(validate_inventory(&data).is_err());
    }
}

#[cfg(test)]
mod structured_vault_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn documents_links_ledger_survive_encryption_backup_and_restore() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("receipt.pdf");
        let plaintext = b"%PDF-1.4\nsynthetic attached document\n";
        fs::write(&source, plaintext).unwrap();
        let document = crate::features::read_document(&source).unwrap();
        let doc_id = document.id.clone();
        let mut vault = Vault::new(dir.path().join("vault.armory"));
        let pass = "structured test vault passphrase";
        vault.create(pass).unwrap();
        let inventory = Inventory {
            records: vec![
                json!({"id":"firearm","make":"Example","model":"Firearm","type":"Rifle","status":"Owned","documents":[document]}),
                json!({"id":"optic","category":"optics","make":"Example","model":"Scope","type":"Rifle scope","status":"Owned","firearmId":"firearm"}),
                json!({"id":"ammo","category":"ammunition","make":"Example","model":"Lot","type":"Rifle","status":"Owned","quantity":"90","transactions":[
                    {"id":"opening","kind":"opening","delta":100,"occurredOn":"2026-10-28","note":"Opening balance","createdAt":1},
                    {"id":"use","kind":"usage","delta":-10,"occurredOn":"2026-10-28","note":"Synthetic use","createdAt":2}
                ]}),
            ],
        };
        let saved = vault.save(&inventory).unwrap();
        assert_eq!(
            saved.records[1]["assignmentHistory"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let bytes = fs::read(&vault.path).unwrap();
        let disk = String::from_utf8(bytes.clone()).unwrap();
        assert!(!disk.contains("receipt.pdf"));
        assert!(!disk.contains("synthetic attached document"));
        assert!(source.exists());
        let mut bad = saved.clone();
        bad.records[0]["documents"][0]["size"] = json!(1);
        assert!(vault.save(&bad).is_err());
        assert_eq!(bytes, fs::read(&vault.path).unwrap());
        let backup = dir.path().join("backup.armory");
        vault.export(&backup).unwrap();
        vault.lock();
        let output = dir.path().join("export.pdf");
        assert!(vault.export_document("firearm", &doc_id, &output).is_err());
        assert!(!output.exists());
        let reopened = vault.unlock(pass).unwrap();
        assert_eq!(reopened.records, saved.records);
        vault.export_document("firearm", &doc_id, &output).unwrap();
        assert_eq!(fs::read(&output).unwrap(), plaintext);
        let protected = vault.path.clone();
        assert!(vault
            .export_document("firearm", &doc_id, &protected)
            .is_err());
        let mut restored = Vault::new(dir.path().join("restored.armory"));
        assert_eq!(
            restored.restore(&backup, pass, false, "").unwrap().records,
            saved.records
        );
    }
    #[test]
    fn extreme_ammo_delta_is_rejected_without_panicking() {
        let inventory = Inventory {
            records: vec![
                json!({"id":"ammo","category":"ammunition","make":"Example","model":"Lot","type":"Rifle","status":"Owned","quantity":"0","transactions":[{"id":"opening","kind":"opening","delta":i64::MIN,"occurredOn":"2026-10-28","note":"","createdAt":1}]}),
            ],
        };
        assert!(validate_inventory(&inventory).is_err());
    }
}

#[cfg(test)]
mod capacity_tests {
    use super::*;
    #[test]
    fn capacity_boundary_and_encrypted_file_budget() {
        assert_eq!(MAX_PLAIN, 256 * 1024 * 1024);
        assert!(validate_plain_size(64 * 1024 * 1024 + 1).is_ok());
        assert!(validate_plain_size(MAX_PLAIN).is_ok());
        assert!(validate_plain_size(MAX_PLAIN + 1).is_err());
        let encoded_body = (MAX_PLAIN + 16).div_ceil(3) * 4;
        assert!(encoded_body as u64 + 16384 < MAX_FILE);
    }
    #[test]
    #[ignore = "Manual capacity smoke test: roughly 80 MiB of synthetic inventory"]
    fn larger_than_old_limit_round_trip() {
        use std::time::Instant;
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::new(dir.path().join("large.armory"));
        let pass = "synthetic capacity test passphrase";
        vault.create(pass).unwrap();
        let content = vec![b'x'; 5 * 1024 * 1024];
        let data = STANDARD.encode(&content);
        let documents: Vec<_> = (0..12)
            .map(|index| {
                serde_json::json!({
                    "id":format!("doc-{index}"),"name":format!("synthetic-{index}.txt"),
                    "mediaType":"text/plain","size":content.len(),"data":data,"addedAt":1
                })
            })
            .collect();
        let inventory = Inventory {
            records: vec![serde_json::json!({
                "id":"large-record","make":"Synthetic","model":"Capacity test","type":"Rifle","status":"Owned","documents":documents
            })],
        };
        let size = serde_json::to_vec(&inventory).unwrap().len();
        assert!(size > 64 * 1024 * 1024 && size < MAX_PLAIN);
        let start = Instant::now();
        vault.save(&inventory).unwrap();
        let save_time = start.elapsed();
        let file_size = fs::metadata(&vault.path).unwrap().len();
        assert!(file_size > 100 * 1024 * 1024 && file_size < MAX_FILE);
        drop(inventory);
        vault.lock();
        let start = Instant::now();
        let loaded = vault.unlock(pass).unwrap();
        let unlock_time = start.elapsed();
        assert_eq!(loaded.records[0]["documents"].as_array().unwrap().len(), 12);
        assert_eq!(
            loaded.records[0]["documents"][11]["data"].as_str().unwrap(),
            data
        );
        println!("Synthetic inventory: {:.1} MiB; encrypted file: {:.1} MiB; save: {:.2}s; unlock: {:.2}s",
            size as f64/1048576.0,file_size as f64/1048576.0,save_time.as_secs_f64(),unlock_time.as_secs_f64());
    }
}
