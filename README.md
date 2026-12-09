# Armory — Private Inventory

A Windows desktop inventory for firearms, ammunition, optics, and accessories, stored in an encrypted local vault. No server, account, or cloud sync is required.

## Install and first use

1. Download the Windows x64 installer from [Releases](https://github.com/ratte-source/armory/releases). Local builds produce `src-tauri/target/release/bundle/nsis/Armory_<version>_x64-setup.exe`. Builds are unsigned.
2. Choose a unique passphrase of at least 16 characters.
3. Save the generated **Armory recovery key** somewhere safe and separate from your passphrase. It is shown once, and you must confirm you saved it before the inventory opens.
4. Add records, or use **Import JSON** to load a JSON export. Import replaces the inventory after confirmation; activity journal history is kept.
5. Use **Encrypted backup** to save a `.armory` file on another drive or device, and test restoring it before relying on it.

There is no password reset service. Losing both the passphrase and the recovery key means losing access to the vault.

## Features

- **Categories:** Firearms, Ammunition, Optics, and Accessories, each with its own fields, search, type and status filters, sorting, and totals. Ammunition records are lots with a round count; accessory records can group identical units. Values are totals for the whole record.
- **Record details:** Cards and a compact table open a read-only view. Firearms have Overview, Equipment, Activity, and Documents tabs. Use **Edit record** to make changes.
- **Linked equipment:** Assign an optic or accessory to a firearm from the equipment record. Assignment history is recorded automatically, and deleting a firearm unassigns its equipment.
- **Caliber picker:** Firearm entry offers the caliber labels saved under Ammunition, or a custom value. It doesn't infer compatibility between labels.
- **Documents:** Attach PDF, PNG, JPEG, UTF-8 text, and DOCX files (8 MiB each, 20 per record). They're encrypted with the record and included in backups. **Export decrypted copy** writes an unencrypted copy to a location you choose.
- **Ammunition ledger:** A saved lot's quantity changes only through purchases, usage, and counted adjustments. History is append-only (up to 2,000 entries per lot) and balances can't go negative.
- **Activity journal:** Log range visits with one or more firearm/lot entries and a live preview of the rounds deducted. A visit and its ammunition deductions save together or not at all. Each visit can be reversed once; the original stays in the history.
- **Maintenance:** Record cleaning, inspection, professional service, and battery replacement, with optional due dates or recorded-round intervals shown as in-app reminders. Recorded rounds come from the journal and aren't a lifetime round count.
- **Keyboard shortcuts:** Ctrl+K focuses search, Ctrl+N adds a record, Ctrl+S saves the open form, and Ctrl+, opens Settings.

## Settings

Open **Settings** in the header (or press Ctrl+,) to customize the app. Changes preview immediately; **Cancel** reverts them and **Reset to defaults** restores the original look.

- **Colors:** Graphite, Midnight, Slate, Light, or High contrast theme, with a preset or custom accent color. Accents are adjusted automatically when needed so text stays readable.
- **Background:** Accent glow, solid, gradient, grid, or dots, with an optional custom background color.
- **Text and spacing:** Text size (90–125%), comfortable or compact density, rounded or square corners, and reduced motion.
- **Layout:** Sidebar on the left or right, compact/standard/large cards, the inventory view and page to open after unlocking, and whether to show the summary statistics.

Settings are saved in `settings.json` beside the vault, unencrypted, so they can style the unlock screen. The file only holds these choices and colors, never inventory details or search text. Changing settings requires an unlocked vault. A missing or damaged settings file falls back to the defaults.

## Storage

Data lives in `%LOCALAPPDATA%\com.armory.inventory\`. The unlock screen shows the path of `vault.armory`, a small manifest holding format information and the encrypted key wrappers. It points to an `armory-<random>.db` SQLCipher database in the same folder. Both files are required: use **Encrypted backup** rather than copying files by hand.

- SQLCipher encrypts record details, document names and contents, photos, and histories. Armory sets no total size or record-count limit; photos are limited to 4 MiB.
- Edits use database transactions. Photos load only for visible cards and open records; documents are decrypted only when exported. Record details and histories are loaded into memory for filtering and links, so very large collections use more memory.
- **Encrypted backup** writes the manifest and database into one portable `.armory` file. Restore checks the credential, database integrity, and every record before switching over. If it fails, the current vault is left unchanged.
- `vault.previous` keeps the previous manifest after a restore or legacy migration. It isn't a snapshot of every edit. After a restore, the app keeps the current database and the one `vault.previous` references, and deletes older databases neither file references.
- Vaults from versions before 0.4.0 are migrated to SQLCipher on first unlock. The original is kept as `vault.legacy.armory` and still opens with the passphrase in use at migration. Delete it once you no longer need to roll back.

## Unlock, lock, and recovery

- The vault locks on **Lock vault**, after five minutes of inactivity, when Windows locks, and when the app window is hidden (except while the new recovery key is on screen).
- Locking discards the key and clears records, forms, photos, and credentials from the interface. Native key material is zeroized; copies held by the WebView or Windows can't be guaranteed erased.
- **Use recovery key** unlocks the vault and sets a new passphrase. The recovery key itself doesn't change.
- **Security** changes the passphrase. Afterwards, `vault.previous` is re-wrapped with the new passphrase (or removed), so the old passphrase no longer opens anything in the storage folder.
- Changing the passphrase doesn't rotate the vault key. Existing backups still open with the passphrase that applied when they were made, and with the recovery key. Export a new backup after changing your passphrase.
- **Restore encrypted backup** replaces, rather than merges, the current inventory. Use the backup's passphrase, or its recovery key plus a new passphrase.

## Security design and limits

- SQLCipher (bundled with OpenSSL) encrypts and authenticates database pages. Temporary storage stays in memory and commits are fully synchronous.
- A random 256-bit vault key is wrapped separately by a passphrase-derived key and by a random 256-bit recovery key, using AES-256-GCM with fresh 96-bit nonces. Wrappers are bound to the vault ID and format version.
- Passphrases are stretched with Argon2id v19 (64 MiB, 3 passes, 1 lane, random 128-bit salt).
- The manifest contains format details, a random database name, salts, nonces, and wrapped keys. File sizes and timestamps remain visible.
- The interface has no filesystem, shell, or network access, loads no remote content, and runs under a strict content security policy. Its only extra permission is setting the text-size zoom. Native file access uses fixed vault paths or file dialogs you choose. Developer tools are disabled and only one instance can run.
- Encryption protects the files while locked. It doesn't protect against malware, screenshots, a compromised Windows session, or someone using the unlocked app, and it doesn't securely erase old data from disk.
- Armory uses established cryptographic libraries but hasn't been independently audited. Windows Hello, cloud sync, automatic off-device backups, and recovery-key rotation aren't implemented.

## Development

Requirements: Node.js 24, Rust 1.97.1 (MSVC), Microsoft C++ Build Tools (Desktop development with C++), WebView2, and Strawberry Perl on PATH (needed to build the bundled OpenSSL and SQLCipher).

```powershell
npm ci
npm run check
npm test
npm run test:native
npm run dev
npm run build
```

The installer is written to `src-tauri/target/release/bundle/nsis/`. Tests use temporary folders and synthetic data and never open an existing vault. Note that `npm run dev` uses the same app data folder as the installed app.

## Release workflow

The Windows workflow runs the publication check, JavaScript checks and tests, Rust formatting, native tests, Clippy, and the installer build on pull requests and pushes to `main`. After a successful build on `main`, it publishes a release for the current version if one doesn't exist yet; existing releases are never overwritten.

To release a new version:

1. Update the version in `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, and the labels in `frontend/index.html`.
2. Add a `## Version <version> — <title>` section below. Its text becomes the release notes, and CI fails without it.
3. If dependencies changed, run `python scripts/generate-notices.py` (needs `cargo install cargo-about --locked --features cli`) to update `THIRD_PARTY_NOTICES.txt`. CI fails if it is out of date.

Installers and `SHA256SUMS.txt` are built on a clean GitHub-hosted runner. See [SECURITY.md](SECURITY.md) for the publication review process and how to report vulnerabilities.

## License

Armory is licensed under either of the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), at your option. Third-party components bundled in the Windows build, including SQLCipher and OpenSSL, are listed with their licenses in [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt), which the installer also includes.

## Version 0.6.2 — Customization

- New **Settings** dialog for themes, accent and background colors, text size, density, corners, motion, sidebar position, card size, start page, default inventory view, and statistics visibility.

## Version 0.6.1 — Security and reliability fixes

- Changing the passphrase or recovering the vault re-wraps `vault.previous` with the new passphrase, or removes it when it only describes the current database. The old passphrase no longer opens anything in the storage folder.
- JSON import keeps activity journal history. Previously, import failed once any journal event existed.
- The one-time recovery key stays on screen if the window is hidden during setup.
- After a restore, the database that neither manifest references any more is deleted.
- Photos are cached for the session (cleared on lock), so searching no longer decrypts every visible photo again. Saves, journal entries, and document exports do less repeated work.

No storage format change. Vaults and backups from 0.6.0 open unchanged. Changing the passphrase does not rotate the master key: older backups still open with the passphrase or recovery key that was current when they were made.

## Earlier versions

- **0.6.0:** Record detail views, compact table, activity journal with range visits, reversals, and maintenance reminders, collapsible form sections, unsaved-change warnings, and keyboard shortcuts. Vaults containing journal events can't be opened by 0.5.x or earlier.
- **0.5.0:** Interface redesign with graphite surfaces and cyan accents. No storage changes.
- **0.4.0:** SQLCipher storage with binary attachments, on-demand photos, 50-card pages, streamed backups, and migration from earlier vaults. Older versions can't read SQLCipher vaults or backups.
- **0.3.x:** Linked equipment, caliber picker, encrypted documents, and the ammunition ledger.
- **0.2.0:** Ammunition, Optics, and Accessories categories.
