//! SQLCipher storage. The small public manifest contains wrapped keys only.
//! Inventory, filenames, history, and binary attachments live in encrypted pages.
use crate::{
    features,
    vault::{self, Created, Envelope, Inventory, IDLE_LIMIT, KDF},
};
use atomic_write_file::AtomicWriteFile;
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Instant,
};
use zeroize::Zeroizing;
type Result<T> = std::result::Result<T, String>;
const MAGIC: &[u8; 8] = b"ARMORYDB";
const DB_ERROR: &str =
    "Could not access encrypted database. Check your credential, disk space, and backup.";
const PHOTO: &str = "armory-photo";
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    version: u32,
    database: String,
    envelope: Envelope,
}
struct Session {
    connection: Connection,
    key: Zeroizing<[u8; 32]>,
    manifest: Manifest,
    last_active: Instant,
}
pub struct Vault {
    pub path: PathBuf,
    session: Option<Session>,
    pending_lock: bool,
}
struct Candidate {
    path: PathBuf,
    keep: bool,
}
impl Candidate {
    fn new(path: PathBuf) -> Self {
        Self { path, keep: false }
    }
}
impl Drop for Candidate {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
            let _ = fs::remove_file(format!("{}-journal", self.path.display()));
        }
    }
}
fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| DB_ERROR.into())
}
fn io<T>(r: std::io::Result<T>) -> Result<T> {
    r.map_err(|_| {
        "Could not write encrypted storage. Check disk space and folder permissions.".into()
    })
}
fn manifest(bytes: &[u8]) -> Result<Manifest> {
    let m: Manifest = serde_json::from_slice(bytes).map_err(|_| "Invalid database manifest.")?;
    if m.format != "armory-sqlcipher"
        || m.version != 1
        || m.envelope.kdf != KDF
        || m.envelope.version != 1
        || !m.database.starts_with("armory-")
        || !m.database.ends_with(".db")
        || m.database.len() != 35
        || !m.database[7..32].bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("Unsupported database manifest.".into());
    }
    Ok(m)
}
fn read_manifest(path: &Path) -> Result<Manifest> {
    let mut bytes = Vec::new();
    io(File::open(path))?
        .take(16385)
        .read_to_end(&mut bytes)
        .map_err(|_| DB_ERROR)?;
    if bytes.len() > 16384 {
        return Err("Invalid database manifest.".into());
    }
    manifest(&bytes)
}
fn filename() -> String {
    let b = vault::random::<13>();
    format!(
        "armory-{}.db",
        &b.iter().map(|v| format!("{v:02x}")).collect::<String>()[..25]
    )
}
fn connect(path: &Path, key: &[u8; 32], create: bool) -> Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | if create {
            OpenFlags::SQLITE_OPEN_CREATE
        } else {
            OpenFlags::empty()
        };
    let c = db(Connection::open_with_flags(path, flags))?;
    // Binary key passed directly to SQLCipher, never interpolated into SQL or logs.
    let rc = unsafe { rusqlite::ffi::sqlite3_key(c.handle(), key.as_ptr().cast(), 32) };
    if rc != rusqlite::ffi::SQLITE_OK {
        return Err(DB_ERROR.into());
    }
    let version: String = db(c.query_row("PRAGMA cipher_version", [], |r| r.get(0)))?;
    if version.is_empty() {
        return Err("SQLCipher encryption is unavailable.".into());
    }
    db(c.execute_batch("PRAGMA cipher_memory_security=ON; PRAGMA temp_store=MEMORY; PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; PRAGMA secure_delete=ON; PRAGMA foreign_keys=ON; PRAGMA cache_size=-8192;"))?;
    db(c.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
        r.get::<_, i64>(0)
    }))?;
    Ok(c)
}
fn initialize(c: &Connection, id: &str) -> Result<()> {
    db(c.execute_batch("CREATE TABLE info(version INTEGER NOT NULL, vault_id TEXT NOT NULL); CREATE TABLE records(id TEXT PRIMARY KEY, metadata TEXT NOT NULL); CREATE TABLE assets(record_id TEXT NOT NULL REFERENCES records(id) ON DELETE CASCADE, id TEXT NOT NULL, media TEXT NOT NULL, data BLOB NOT NULL, PRIMARY KEY(record_id,id));"))?;
    db(c.execute("INSERT INTO info VALUES(1,?1)", [id]))?;
    Ok(())
}
fn verify(c: &Connection, m: &Manifest) -> Result<()> {
    let (version, id): (u32, String) =
        db(c.query_row("SELECT version,vault_id FROM info", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        }))?;
    if version != 1 || id != m.envelope.vault_id {
        return Err("Database identity or schema mismatch.".into());
    }
    Ok(())
}
fn metadata(c: &Connection) -> Result<Inventory> {
    let mut stmt = db(c.prepare("SELECT metadata FROM records ORDER BY rowid"))?;
    let rows = db(stmt.query_map([], |r| r.get::<_, String>(0)))?;
    let mut records = Vec::new();
    for row in rows {
        records.push(serde_json::from_str(&db(row)?).map_err(|_| "Invalid encrypted record.")?);
    }
    Ok(Inventory { records })
}
fn stripped(inventory: &Inventory) -> Inventory {
    Inventory {
        records: inventory
            .records
            .iter()
            .cloned()
            .map(|mut r| {
                r.as_object_mut().unwrap().remove("documents");
                r["photo"] = json!("");
                r
            })
            .collect(),
    }
}
fn validate_metadata(inventory: &Inventory) -> Result<()> {
    if inventory.records.iter().any(|r| !r.is_object()) {
        return Err("Invalid inventory record.".into());
    }
    vault::validate_fields(&stripped(inventory))?;
    crate::journal::validate(inventory)?;
    features::validate_metadata(&inventory.records)
}
fn asset(c: &Connection, rid: &str, id: &str) -> Result<(String, Zeroizing<Vec<u8>>)> {
    let (media, data): (String, Vec<u8>) = db(c.query_row(
        "SELECT media,data FROM assets WHERE record_id=?1 AND id=?2",
        params![rid, id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ))?;
    Ok((media, Zeroizing::new(data)))
}
fn put(c: &Connection, rid: &str, id: &str, media: &str, data: &[u8]) -> Result<()> {
    db(c.execute("INSERT INTO assets VALUES(?1,?2,?3,?4) ON CONFLICT(record_id,id) DO UPDATE SET media=excluded.media,data=excluded.data WHERE media!=excluded.media OR data!=excluded.data",params![rid,id,media,data]))?;
    Ok(())
}
/// `previous` must be the current stored metadata (`metadata(c)`); callers that already
/// loaded it pass it in so large inventories are read and parsed only once per write.
fn write_records(
    c: &mut Connection,
    previous: &Inventory,
    incoming: &Inventory,
    history: bool,
) -> Result<Inventory> {
    let old_by_id: HashMap<&str, &Value> = previous
        .records
        .iter()
        .filter_map(|r| r["id"].as_str().map(|id| (id, r)))
        .collect();
    let mut normalized = Inventory {
        records: if history {
            features::prepare_metadata(&previous.records, &incoming.records)?
        } else {
            incoming.records.clone()
        },
    };
    validate_metadata(&normalized)?;
    let tx = db(c.transaction())?;
    let ids: HashSet<_> = normalized
        .records
        .iter()
        .filter_map(|r| r["id"].as_str())
        .collect();
    for r in &previous.records {
        if !ids.contains(r["id"].as_str().unwrap_or("")) {
            db(tx.execute(
                "DELETE FROM records WHERE id=?1",
                [r["id"].as_str().unwrap_or("")],
            ))?;
        }
    }
    for record in &mut normalized.records {
        let rid = record["id"]
            .as_str()
            .ok_or("Missing record ID.")?
            .to_string();
        let old = old_by_id.get(rid.as_str()).copied();
        if old == Some(&*record) {
            continue;
        }
        let photo = record["photo"].as_str().unwrap_or("").to_string();
        let mut assets = HashSet::new();
        // Create the parent before new binary assets; the whole change rolls back on error.
        db(tx.execute("INSERT OR IGNORE INTO records VALUES(?1,'{}')", [&rid]))?;
        if photo == PHOTO {
            if !old.is_some_and(|r| r["photo"] == PHOTO) {
                return Err("Stored photo reference does not exist.".into());
            }
            assets.insert("photo".to_string());
        } else if !photo.is_empty() {
            let mut check = record.clone();
            check.as_object_mut().unwrap().remove("documents");
            vault::validate_fields(&Inventory {
                records: vec![check],
            })?;
            let (media, data) = photo.split_once(',').ok_or("Invalid photo.")?;
            let bytes = Zeroizing::new(
                STANDARD
                    .decode(data)
                    .map_err(|_| "Invalid photo encoding.")?,
            );
            put(&tx, &rid, "photo", media, &bytes)?;
            assets.insert("photo".into());
            record["photo"] = json!(PHOTO);
        }
        if let Some(documents) = record.get_mut("documents").and_then(Value::as_array_mut) {
            for value in documents {
                let mut d: features::Document = serde_json::from_value(value.clone())
                    .map_err(|_| "Invalid document metadata.")?;
                let aid = format!("doc:{}", d.id);
                if d.data.is_empty() {
                    let previous_doc = old
                        .and_then(|r| r["documents"].as_array())
                        .and_then(|ds| ds.iter().find(|v| v["id"] == d.id));
                    if previous_doc != Some(&*value) {
                        return Err("Stored document reference was changed or is missing.".into());
                    }
                } else {
                    let bytes = features::document_bytes(&d)?;
                    put(&tx, &rid, &aid, &d.media_type, &bytes)?;
                }
                assets.insert(aid);
                d.data.clear();
                *value = serde_json::to_value(d).map_err(|_| "Invalid document.")?;
            }
        }
        let existing: Vec<String> = {
            let mut st = db(tx.prepare("SELECT id FROM assets WHERE record_id=?1"))?;
            let rows = db(st.query_map([&rid], |r| r.get(0)))?;
            rows.collect::<rusqlite::Result<_>>()
                .map_err(|_| DB_ERROR)?
        };
        for aid in existing {
            if !assets.contains(&aid) {
                db(tx.execute(
                    "DELETE FROM assets WHERE record_id=?1 AND id=?2",
                    params![rid, aid],
                ))?;
            }
        }
        let value = serde_json::to_string(record).map_err(|_| "Could not encode record.")?;
        db(tx.execute(
            "UPDATE records SET metadata=?2 WHERE id=?1 AND metadata!=?2",
            params![rid, value],
        ))?;
    }
    db(tx.commit())?;
    Ok(normalized)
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
        self.session = None;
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
        self.session.as_mut().ok_or("Vault is locked.")?.last_active = Instant::now();
        Ok(())
    }
    fn location(&self, m: &Manifest) -> PathBuf {
        self.path.with_file_name(&m.database)
    }
    fn publish(&self, m: &Manifest) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            io(fs::create_dir_all(parent))?;
        }
        let previous_path = self.path.with_extension("previous");
        let current = read_manifest(&self.path).ok().map(|c| c.database);
        let previous_manifest = read_manifest(&previous_path).ok();
        let stale = previous_manifest.as_ref().map(|p| p.database.clone());
        if current.as_deref() == Some(m.database.as_str()) {
            // Only the passphrase wrapper changed (passphrase change or recovery). A
            // `.previous` file for the same vault wraps the same master key with the old
            // passphrase, which would keep unlocking current data. Drop it when it is
            // just an older manifest of this database, otherwise re-wrap it so the
            // rollback snapshot stays usable with the new passphrase only.
            match previous_manifest {
                Some(p) if p.database == m.database => io(fs::remove_file(&previous_path))?,
                Some(mut p) if p.envelope.vault_id == m.envelope.vault_id => {
                    p.envelope.salt = m.envelope.salt.clone();
                    p.envelope.password_key = m.envelope.password_key.clone();
                    vault::atomic_write(
                        &previous_path,
                        &serde_json::to_vec(&p).map_err(|_| "Could not encode manifest.")?,
                    )?
                }
                Some(_) => {}
                None => {
                    if let Ok(mut legacy) = vault::read_envelope(&previous_path) {
                        if legacy.vault_id == m.envelope.vault_id {
                            legacy.salt = m.envelope.salt.clone();
                            legacy.password_key = m.envelope.password_key.clone();
                            vault::atomic_write(
                                &previous_path,
                                &serde_json::to_vec(&legacy)
                                    .map_err(|_| "Could not encode vault.")?,
                            )?
                        }
                    }
                }
            }
        } else if self.path.exists() {
            let previous = io(fs::read(&self.path))?;
            vault::atomic_write(&previous_path, &previous)?;
        }
        vault::atomic_write(
            &self.path,
            &serde_json::to_vec(m).map_err(|_| "Could not encode manifest.")?,
        )?;
        // A database referenced only by the overwritten `.previous` manifest is no
        // longer reachable from the app. Remove it instead of accumulating copies.
        if let Some(orphan) = stale {
            if orphan != m.database && current.as_deref() != Some(orphan.as_str()) {
                let orphan = self.path.with_file_name(orphan);
                let _ = fs::remove_file(format!("{}-journal", orphan.display()));
                let _ = fs::remove_file(orphan);
            }
        }
        Ok(())
    }
    fn activate(
        &mut self,
        m: Manifest,
        key: Zeroizing<[u8; 32]>,
        c: Connection,
    ) -> Result<Inventory> {
        verify(&c, &m)?;
        let inventory = metadata(&c)?;
        validate_metadata(&inventory)?;
        self.session = Some(Session {
            connection: c,
            key,
            manifest: m,
            last_active: Instant::now(),
        });
        self.pending_lock = false;
        Ok(inventory)
    }
    fn install(
        &mut self,
        e: Envelope,
        key: Zeroizing<[u8; 32]>,
        inventory: &Inventory,
    ) -> Result<Inventory> {
        if let Some(parent) = self.path.parent() {
            io(fs::create_dir_all(parent))?;
        }
        let m = Manifest {
            format: "armory-sqlcipher".into(),
            version: 1,
            database: filename(),
            envelope: e,
        };
        let path = self.location(&m);
        let mut candidate = Candidate::new(path.clone());
        let mut c = connect(&path, &key, true)?;
        initialize(&c, &m.envelope.vault_id)?;
        write_records(&mut c, &Inventory { records: vec![] }, inventory, false)?;
        verify(&c, &m)?;
        self.publish(&m)?;
        candidate.keep = true;
        self.activate(m, key, c)
    }
    pub fn create(&mut self, password: &str) -> Result<Created> {
        if self.exists() {
            return Err("A vault already exists.".into());
        }
        vault::password_ok(password)?;
        let key = Zeroizing::new(vault::random::<32>());
        let recovery = Zeroizing::new(vault::random::<32>());
        let salt = vault::random::<16>();
        let id = STANDARD.encode(vault::random::<16>());
        let derived = vault::derive(password, &salt)?;
        let e = Envelope {
            format: "armory-vault".into(),
            version: 1,
            vault_id: id.clone(),
            kdf: KDF.into(),
            salt: STANDARD.encode(salt),
            password_key: vault::seal(&derived, &key[..], &vault::aad(&id, "password"))?,
            recovery_key: vault::seal(&recovery, &key[..], &vault::aad(&id, "recovery"))?,
            contents: vault::seal(&key, b"", &vault::aad(&id, "contents"))?,
        };
        let inventory = self.install(e, key, &Inventory { records: vec![] })?;
        Ok(Created {
            inventory,
            recovery_key: format!("ARMORY-{}", URL_SAFE_NO_PAD.encode(&recovery[..])),
        })
    }
    fn credential(e: &Envelope, credential: &str, recovery: bool) -> Result<Zeroizing<[u8; 32]>> {
        if credential.len() > 4096 {
            return Err("Invalid credential.".into());
        }
        let wrapping = if recovery {
            vault::parse_recovery(credential)?
        } else {
            let salt = STANDARD.decode(&e.salt).map_err(|_| DB_ERROR)?;
            vault::derive(credential, &salt)?
        };
        let role = if recovery { "recovery" } else { "password" };
        vault::decode_key(&vault::open(
            &wrapping,
            if recovery {
                &e.recovery_key
            } else {
                &e.password_key
            },
            &vault::aad(&e.vault_id, role),
        )?)
    }
    fn rewrap(e: &mut Envelope, key: &[u8; 32], password: &str) -> Result<()> {
        vault::password_ok(password)?;
        let salt = vault::random::<16>();
        let derived = vault::derive(password, &salt)?;
        e.salt = STANDARD.encode(salt);
        e.password_key = vault::seal(&derived, key, &vault::aad(&e.vault_id, "password"))?;
        Ok(())
    }
    fn legacy(
        &mut self,
        path: &Path,
        credential: &str,
        recovery: bool,
        password: &str,
    ) -> Result<Inventory> {
        let mut e = vault::read_envelope(path)?;
        let key = Self::credential(&e, credential, recovery)?;
        let bytes = vault::open(&key, &e.contents, &vault::aad(&e.vault_id, "contents"))?;
        let inventory: Inventory =
            serde_json::from_slice(&bytes).map_err(|_| "Invalid legacy inventory.")?;
        vault::validate_inventory(&inventory)?;
        if recovery {
            Self::rewrap(&mut e, &key, password)?;
        }
        if path == self.path {
            let preserved = self.path.with_extension("legacy.armory");
            if !preserved.exists() {
                vault::atomic_write(&preserved, &io(fs::read(path))?)?;
            }
        }
        // Do not retain the old encoded contents inside the public key manifest.
        e.contents = vault::seal(&key, b"", &vault::aad(&e.vault_id, "contents"))?;
        self.install(e, key, &inventory)
    }
    pub fn unlock(&mut self, password: &str) -> Result<Inventory> {
        self.lock();
        let path = self.path.clone();
        let m = match read_manifest(&path) {
            Ok(m) => m,
            Err(_) => return self.legacy(&path, password, false, ""),
        };
        let key = Self::credential(&m.envelope, password, false)?;
        let c = connect(&self.location(&m), &key, false)?;
        self.activate(m, key, c)
    }
    pub fn recover(&mut self, recovery: &str, password: &str) -> Result<Inventory> {
        self.lock();
        vault::password_ok(password)?;
        let path = self.path.clone();
        let mut m = match read_manifest(&path) {
            Ok(m) => m,
            Err(_) => return self.legacy(&path, recovery, true, password),
        };
        let key = Self::credential(&m.envelope, recovery, true)?;
        let c = connect(&self.location(&m), &key, false)?;
        verify(&c, &m)?;
        Self::rewrap(&mut m.envelope, &key, password)?;
        self.publish(&m)?;
        self.activate(m, key, c)
    }
    pub fn change_password(&mut self, old: &str, new: &str) -> Result<()> {
        self.touch()?;
        let s = self.session.as_ref().ok_or("Vault is locked.")?;
        Self::credential(&s.manifest.envelope, old, false)?;
        let mut m = s.manifest.clone();
        Self::rewrap(&mut m.envelope, &s.key, new)?;
        self.publish(&m)?;
        self.session.as_mut().unwrap().manifest = m;
        Ok(())
    }
    pub fn save(&mut self, inventory: &Inventory) -> Result<Inventory> {
        self.touch()?;
        let c = &mut self.session.as_mut().unwrap().connection;
        let previous = metadata(c)?;
        crate::journal::unchanged(&previous, inventory)?;
        write_records(c, &previous, inventory, true)
    }
    pub fn journal(&mut self, request: crate::journal::Request) -> Result<Inventory> {
        self.touch()?;
        let c = &mut self.session.as_mut().unwrap().connection;
        let previous = metadata(c)?;
        let next = crate::journal::apply(&previous, request)?;
        write_records(c, &previous, &next, true)
    }
    /// Returns a document's stored filename without decrypting its contents.
    pub fn document_name(&mut self, rid: &str, did: &str) -> Result<String> {
        self.touch()?;
        let c = &self.session.as_ref().unwrap().connection;
        let text: String = db(c.query_row(
            "SELECT metadata FROM records WHERE id=?1",
            [rid],
            |r| r.get(0),
        ))?;
        let r: Value = serde_json::from_str(&text).map_err(|_| "Invalid record.")?;
        Ok(features::find_document(&[r], rid, did)?.name)
    }
    pub fn photo(&mut self, rid: &str) -> Result<String> {
        self.touch()?;
        let (media, bytes) = asset(&self.session.as_ref().unwrap().connection, rid, "photo")?;
        Ok(format!("{media},{}", STANDARD.encode(&bytes)))
    }
    pub fn document(&mut self, rid: &str, did: &str) -> Result<features::Document> {
        self.touch()?;
        let c = &self.session.as_ref().unwrap().connection;
        let text: String = db(c.query_row(
            "SELECT metadata FROM records WHERE id=?1",
            [rid],
            |r| r.get(0),
        ))?;
        let r: Value = serde_json::from_str(&text).map_err(|_| "Invalid record.")?;
        let mut d = features::find_document(&[r], rid, did)?;
        let (_, bytes) = asset(c, rid, &format!("doc:{did}"))?;
        d.data = STANDARD.encode(&bytes);
        features::document_bytes(&d)?;
        Ok(d)
    }
    fn protect(&self, path: &Path) -> Result<()> {
        if let (Some(parent), Some(storage)) = (path.parent(), self.path.parent()) {
            if let (Ok(parent), Ok(storage)) = (parent.canonicalize(), storage.canonicalize()) {
                if parent
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&storage.to_string_lossy())
                {
                    return Err("Export outside the active storage folder to protect database and recovery files.".into());
                }
            }
        }
        let target = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let same = |p: PathBuf| p.canonicalize().unwrap_or(p) == target;
        if same(self.path.clone())
            || same(self.path.with_extension("previous"))
            || same(self.path.with_extension("legacy.armory"))
            || self
                .session
                .as_ref()
                .is_some_and(|s| same(self.location(&s.manifest)))
        {
            return Err("Choose a separate export location.".into());
        }
        Ok(())
    }
    pub fn export_document(&mut self, rid: &str, did: &str, path: &Path) -> Result<()> {
        self.protect(path)?;
        let d = self.document(rid, did)?;
        if path.extension().map(|e| e.to_ascii_lowercase())
            != Path::new(&d.name)
                .extension()
                .map(|e| e.to_ascii_lowercase())
        {
            return Err("Keep the original document extension.".into());
        }
        vault::atomic_write(path, &features::document_bytes(&d)?)
    }
    pub fn export(&mut self, path: &Path) -> Result<()> {
        self.touch()?;
        self.protect(path)?;
        let s = self.session.as_ref().unwrap();
        // Hold SQLite's shared read lock while streaming rollback-journal storage.
        let _snapshot = db(s.connection.unchecked_transaction())?;
        db(s.connection
            .query_row("SELECT count(*) FROM sqlite_master", [], |r| {
                r.get::<_, i64>(0)
            }))?;
        let bytes =
            serde_json::to_vec(&s.manifest).map_err(|_| "Could not encode backup header.")?;
        let mut output = io(AtomicWriteFile::options().open(path))?;
        io(output.write_all(MAGIC))?;
        io(output.write_all(&(bytes.len() as u32).to_le_bytes()))?;
        io(output.write_all(&bytes))?;
        let mut source = io(File::open(self.location(&s.manifest)))?;
        io(std::io::copy(&mut source, &mut output))?;
        io(output.commit())
    }
    pub fn restore(
        &mut self,
        path: &Path,
        credential: &str,
        recovery: bool,
        password: &str,
    ) -> Result<Inventory> {
        self.lock();
        if recovery {
            vault::password_ok(password)?;
        }
        let mut input = io(File::open(path))?;
        let mut magic = [0; 8];
        io(input.read_exact(&mut magic))?;
        if &magic != MAGIC {
            if let Ok(m) = read_manifest(path) {
                let key = Self::credential(&m.envelope, credential, recovery)?;
                let source = path.with_file_name(&m.database);
                return self.restore_database(m, key, &source, recovery, password);
            }
            return self.legacy(path, credential, recovery, password);
        }
        let mut length = [0; 4];
        io(input.read_exact(&mut length))?;
        let length = u32::from_le_bytes(length) as usize;
        if length > 16384 {
            return Err("Invalid backup header.".into());
        }
        let mut bytes = vec![0; length];
        io(input.read_exact(&mut bytes))?;
        let mut m = manifest(&bytes)?;
        let key = Self::credential(&m.envelope, credential, recovery)?;
        m.database = filename();
        let destination = self.location(&m);
        if let Some(parent) = destination.parent() {
            io(fs::create_dir_all(parent))?;
        }
        let mut output = io(AtomicWriteFile::options().open(&destination))?;
        io(std::io::copy(&mut input, &mut output))?;
        io(output.commit())?;
        self.finish_restore(m, key, recovery, password)
    }
    fn restore_database(
        &mut self,
        mut m: Manifest,
        key: Zeroizing<[u8; 32]>,
        source: &Path,
        recovery: bool,
        password: &str,
    ) -> Result<Inventory> {
        let name = filename();
        let dest = self.path.with_file_name(&name);
        let mut source = io(File::open(source))?;
        let mut output = io(AtomicWriteFile::options().open(&dest))?;
        io(std::io::copy(&mut source, &mut output))?;
        io(output.commit())?;
        m.database = name;
        self.finish_restore(m, key, recovery, password)
    }
    fn finish_restore(
        &mut self,
        mut m: Manifest,
        key: Zeroizing<[u8; 32]>,
        recovery: bool,
        password: &str,
    ) -> Result<Inventory> {
        let mut candidate = Candidate::new(self.location(&m));
        let c = connect(&candidate.path, &key, false)?;
        verify(&c, &m)?;
        let errors: Vec<String> = {
            let mut st = db(c.prepare("PRAGMA cipher_integrity_check"))?;
            let rows = db(st.query_map([], |r| r.get(0)))?;
            rows.collect::<rusqlite::Result<_>>()
                .map_err(|_| DB_ERROR)?
        };
        if !errors.is_empty() {
            return Err("Encrypted backup failed its integrity check.".into());
        }
        let check: String = db(c.query_row("PRAGMA integrity_check", [], |r| r.get(0)))?;
        if check != "ok" {
            return Err("Backup database is damaged.".into());
        }
        validate_metadata(&metadata(&c)?)?;
        if recovery {
            Self::rewrap(&mut m.envelope, &key, password)?;
        }
        self.publish(&m)?;
        candidate.keep = true;
        self.activate(m, key, c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    const PASS: &str = "synthetic database test passphrase";
    fn item(id: &str) -> Value {
        json!({"id":id,"make":"Synthetic","model":"Database test","type":"Rifle","status":"Owned","serial":"SYNTHETIC-PRIVATE-SERIAL"})
    }
    fn document(data: &[u8]) -> Value {
        json!({"id":"d1","name":"synthetic.txt","mediaType":"text/plain","size":data.len(),"data":STANDARD.encode(data),"addedAt":1})
    }
    #[test]
    fn journal_atomic_save_assets_backup_and_lock() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::new(dir.path().join("vault.armory"));
        v.create(PASS).unwrap();
        let data = crate::journal::tests::inventory();
        v.save(&data).unwrap();
        let mut bad = serde_json::to_value(crate::journal::tests::request("failed")).unwrap();
        bad["documents"] = json!([{"id":"invalid","name":"bad.txt","mediaType":"text/plain","size":4,"data":"!!!","addedAt":1}]);
        assert!(v.journal(serde_json::from_value(bad).unwrap()).is_err());
        let unchanged = metadata(&v.session.as_ref().unwrap().connection).unwrap();
        assert_eq!(unchanged.records.len(), 3);
        assert_eq!(
            unchanged.records.iter().find(|r| r["id"] == "lot").unwrap()["quantity"],
            "100"
        );
        let mut request = serde_json::to_value(crate::journal::tests::request("visit")).unwrap();
        request["documents"] = json!([{"id":"note","name":"visit.txt","mediaType":"text/plain","size":4,"data":"dGVzdA==","addedAt":1}]);
        let saved = v.journal(serde_json::from_value(request).unwrap()).unwrap();
        assert_eq!(saved.records[2]["quantity"], "50");
        assert!(v.journal(crate::journal::tests::request("visit")).is_err());
        let mut changed = saved.clone();
        changed.records.last_mut().unwrap()["event"]["notes"] = json!("tampered");
        assert!(v.save(&changed).is_err());
        let destination = dir.path().join("export");
        fs::create_dir(&destination).unwrap();
        let backup = destination.join("journal.armory");
        v.export(&backup).unwrap();
        let mut restored = Vault::new(dir.path().join("restored.armory"));
        restored.restore(&backup, PASS, false, "").unwrap();
        let loaded = restored.unlock(PASS).unwrap();
        assert_eq!(loaded.records.len(), 4);
        assert_eq!(
            loaded.records.iter().find(|r| r["id"] == "lot").unwrap()["quantity"],
            "50"
        );
        assert_eq!(restored.document("visit", "note").unwrap().data, "dGVzdA==");
        restored.lock();
        assert!(restored
            .journal(crate::journal::tests::request("locked"))
            .is_err());
    }
    #[test]
    fn database_encrypts_assets_and_preserves_them_on_metadata_edits() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::new(dir.path().join("vault.armory"));
        v.create(PASS).unwrap();
        let mut r = item("f1");
        r["documents"] = json!([document(b"SYNTHETIC-PRIVATE-DOCUMENT")]);
        r["photo"] = json!("data:image/png;base64,iVBORw0KGgo=");
        let mut inv = v.save(&Inventory { records: vec![r] }).unwrap();
        assert_eq!(inv.records[0]["documents"][0]["data"], "");
        assert_eq!(inv.records[0]["photo"], PHOTO);
        let path = v.location(&v.session.as_ref().unwrap().manifest);
        let bytes = fs::read(&path).unwrap();
        assert_ne!(&bytes[..16], b"SQLite format 3\0");
        for secret in [
            b"SYNTHETIC-PRIVATE-SERIAL".as_slice(),
            b"SYNTHETIC-PRIVATE-DOCUMENT".as_slice(),
            b"synthetic.txt".as_slice(),
        ] {
            assert!(!bytes.windows(secret.len()).any(|w| w == secret));
        }
        assert!(connect(&path, &[0; 32], false).is_err());
        inv.records[0]["notes"] = json!("Changed metadata");
        let saved = v.save(&inv).unwrap();
        assert_eq!(saved.records[0]["notes"], "Changed metadata");
        assert_eq!(
            v.document("f1", "d1").unwrap().data,
            STANDARD.encode(b"SYNTHETIC-PRIVATE-DOCUMENT")
        );
        assert_eq!(v.photo("f1").unwrap(), "data:image/png;base64,iVBORw0KGgo=");
        let mut bad = saved.clone();
        bad.records[0]["documents"][0]["name"] = json!("forged.txt");
        assert!(v.save(&bad).is_err());
        assert_eq!(
            metadata(&v.session.as_ref().unwrap().connection)
                .unwrap()
                .records,
            saved.records
        );
        v.lock();
        assert!(v.document("f1", "d1").is_err());
        assert!(v.unlock("wrong passphrase").is_err());
        assert_eq!(v.unlock(PASS).unwrap().records, saved.records);
        v.session.as_mut().unwrap().last_active =
            Instant::now() - IDLE_LIMIT - Duration::from_secs(1);
        assert!(v.photo("f1").is_err());
    }
    #[test]
    fn legacy_migration_preserves_original_and_backup_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.armory");
        let mut old = vault::Vault::new(path.clone());
        let recovery = old.create(PASS).unwrap().recovery_key;
        let mut r = item("f1");
        r["documents"] = json!([document(b"Legacy document")]);
        old.save(&Inventory { records: vec![r] }).unwrap();
        old.lock();
        let original = fs::read(&path).unwrap();
        let mut v = Vault::new(path.clone());
        assert_eq!(v.unlock(PASS).unwrap().records.len(), 1);
        assert_eq!(
            fs::read(path.with_extension("legacy.armory")).unwrap(),
            original
        );
        let export_dir = dir.path().join("exports");
        fs::create_dir(&export_dir).unwrap();
        let backup = export_dir.join("backup.armory");
        v.export(&backup).unwrap();
        assert_eq!(&fs::read(&backup).unwrap()[..8], MAGIC);
        let restored_dir = dir.path().join("restore");
        fs::create_dir(&restored_dir).unwrap();
        let mut restored = Vault::new(restored_dir.join("vault.armory"));
        restored
            .restore(
                &backup,
                &recovery,
                true,
                "new synthetic recovery passphrase",
            )
            .unwrap();
        assert_eq!(
            restored.document("f1", "d1").unwrap().data,
            STANDARD.encode(b"Legacy document")
        );
        restored.lock();
        assert!(restored.unlock(PASS).is_err());
        restored
            .unlock("new synthetic recovery passphrase")
            .unwrap();
        restored
            .change_password(
                "new synthetic recovery passphrase",
                "changed synthetic passphrase",
            )
            .unwrap();
        restored.lock();
        restored.unlock("changed synthetic passphrase").unwrap();
        let before = fs::read(&restored.path).unwrap();
        let bad = dir.path().join("bad.armory");
        let mut bytes = fs::read(&backup).unwrap();
        let last = bytes.len() - 200;
        bytes[last] ^= 1;
        fs::write(&bad, bytes).unwrap();
        assert!(restored.restore(&bad, PASS, false, "").is_err());
        assert_eq!(fs::read(&restored.path).unwrap(), before);
        restored.unlock("changed synthetic passphrase").unwrap();
    }
    #[test]
    fn transaction_failure_preserves_records_and_links_and_ledger() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::new(dir.path().join("vault.armory"));
        v.create(PASS).unwrap();
        let optic = json!({"id":"o1","category":"optics","make":"Synthetic","model":"Scope","type":"Rifle scope","status":"Owned","firearmId":"f1"});
        let ammo = json!({"id":"a1","category":"ammunition","make":"Synthetic","model":"Lot","type":"Rifle","status":"Owned","quantity":"10"});
        let mut inv = v
            .save(&Inventory {
                records: vec![item("f1"), optic, ammo],
            })
            .unwrap();
        assert_eq!(
            inv.records[1]["assignmentHistory"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        inv.records[2]["quantity"] = json!("11");
        assert!(v.save(&inv).is_err());
        inv.records[2]["quantity"] = json!("10");
        let c = &v.session.as_ref().unwrap().connection;
        let pages: i64 = c.query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap();
        c.pragma_update(None, "max_page_count", pages).unwrap();
        inv.records[0]["documents"] = json!([document(&vec![b'x'; 1024 * 1024])]);
        assert!(v.save(&inv).is_err());
        let current = metadata(&v.session.as_ref().unwrap().connection).unwrap();
        assert!(current.records[0].get("documents").is_none());
        v.session
            .as_ref()
            .unwrap()
            .connection
            .pragma_update(None, "max_page_count", 4294967294_i64)
            .unwrap();
        let next = Inventory {
            records: current
                .records
                .into_iter()
                .filter(|r| r["id"] != "f1")
                .collect(),
        };
        let saved = v.save(&next).unwrap();
        assert_eq!(saved.records[0]["firearmId"], "");
    }

    #[test]
    fn passphrase_change_leaves_no_old_wrapper_and_restores_leave_no_orphans() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.armory");
        let previous = path.with_extension("previous");
        let mut v = Vault::new(path.clone());
        v.create(PASS).unwrap();
        v.save(&Inventory {
            records: vec![item("f1")],
        })
        .unwrap();
        let export_dir = dir.path().join("exports");
        fs::create_dir(&export_dir).unwrap();
        let backup = export_dir.join("backup.armory");
        v.export(&backup).unwrap();
        // Restore twice: each restore creates a new database file.
        v.restore(&backup, PASS, false, "").unwrap();
        v.restore(&backup, PASS, false, "").unwrap();
        let dbs = || {
            fs::read_dir(dir.path())
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().ends_with(".db"))
                .count()
        };
        // Current plus the one referenced by `.previous`; the first is not orphaned.
        assert_eq!(dbs(), 2);
        assert!(previous.exists());
        // `.previous` references an older snapshot of the same vault: it is kept but
        // re-wrapped, so the old passphrase cannot unlock it any more.
        v.change_password(PASS, "changed synthetic passphrase")
            .unwrap();
        assert!(previous.exists());
        assert_ne!(
            read_manifest(&previous).unwrap().database,
            read_manifest(&path).unwrap().database
        );
        assert!(v.restore(&previous, PASS, false, "").is_err());
        v.unlock("changed synthetic passphrase").unwrap();
        let wrapper = |p: &Path| {
            serde_json::to_value(read_manifest(p).unwrap().envelope).unwrap()["password_key"]
                .clone()
        };
        assert_eq!(wrapper(&previous), wrapper(&path));
        // A previous manifest for the same database (old wrapper) is removed.
        let mut same = read_manifest(&path).unwrap();
        same.envelope = v.session.as_ref().unwrap().manifest.envelope.clone();
        fs::write(&previous, serde_json::to_vec(&same).unwrap()).unwrap();
        v.change_password("changed synthetic passphrase", "third synthetic passphrase")
            .unwrap();
        assert!(!previous.exists());
        v.lock();
        assert!(v.unlock("changed synthetic passphrase").is_err());
        assert_eq!(
            v.unlock("third synthetic passphrase")
                .unwrap()
                .records
                .len(),
            1
        );
    }
    #[test]
    fn range_events_cannot_carry_maintenance_fields() {
        let mut request = serde_json::to_value(crate::journal::tests::request("visit")).unwrap();
        request["baseline"] = json!(500);
        let request = serde_json::from_value(request).unwrap();
        assert!(crate::journal::apply(&crate::journal::tests::inventory(), request).is_err());
    }
    #[test]
    fn more_than_ten_thousand_metadata_records_are_supported() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::new(dir.path().join("vault.armory"));
        v.create(PASS).unwrap();
        let inventory = Inventory {
            records: (0..10001).map(|i| item(&format!("record-{i}"))).collect(),
        };
        assert_eq!(v.save(&inventory).unwrap().records.len(), 10001);
        v.lock();
        assert_eq!(v.unlock(PASS).unwrap().records.len(), 10001);
    }
    #[test]
    fn manifest_cannot_escape_storage_directory() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::new(dir.path().join("vault.armory"));
        v.create(PASS).unwrap();
        let mut m = v.session.as_ref().unwrap().manifest.clone();
        m.database = "../outside.db".into();
        assert!(manifest(&serde_json::to_vec(&m).unwrap()).is_err());
        assert!(v.export(&v.path.clone()).is_err());
        let dbpath = v.location(&v.session.as_ref().unwrap().manifest);
        assert!(v.export(&dbpath).is_err());
    }
    #[test]
    #[ignore = "Manual disk-capacity test: writes more than 256 MiB of encrypted binary attachments"]
    fn database_grows_beyond_old_vault_cap() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::new(dir.path().join("vault.armory"));
        v.create(PASS).unwrap();
        let content = vec![b'x'; 8 * 1024 * 1024];
        let doc = document(&content);
        let mut inv = Inventory { records: vec![] };
        let start = Instant::now();
        for index in 0..34 {
            let mut r = item(&format!("f{index}"));
            r["documents"] = json!([doc.clone()]);
            inv.records.push(r);
            inv = v.save(&inv).unwrap();
        }
        let path = v.location(&v.session.as_ref().unwrap().manifest);
        let size = fs::metadata(path).unwrap().len();
        assert!(size > 256 * 1024 * 1024);
        v.lock();
        let start_unlock = Instant::now();
        let loaded = v.unlock(PASS).unwrap();
        let unlock = start_unlock.elapsed();
        assert_eq!(loaded.records.len(), 34);
        assert!(serde_json::to_vec(&loaded).unwrap().len() < 100_000);
        assert_eq!(v.document("f33", "d1").unwrap().size, content.len() as u64);
        let export_dir = dir.path().join("exports");
        fs::create_dir(&export_dir).unwrap();
        let backup = export_dir.join("large-backup.armory");
        v.export(&backup).unwrap();
        let mut restored = Vault::new(dir.path().join("restored.armory"));
        restored.restore(&backup, PASS, false, "").unwrap();
        assert_eq!(
            restored.document("f33", "d1").unwrap().size,
            content.len() as u64
        );
        println!("SQLCipher DB {:.1} MiB; write/backup/restore test {:.2}s; metadata unlock {:.2}s; UI payload {} bytes",size as f64/1048576.0,start.elapsed().as_secs_f64(),unlock.as_secs_f64(),serde_json::to_vec(&loaded).unwrap().len());
    }
}
