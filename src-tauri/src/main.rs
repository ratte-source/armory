#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod database;
mod features;
mod journal;
mod settings;
#[allow(dead_code)]
mod vault;
use database::Vault;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::{Emitter, Manager, State};
use vault::{Created, Inventory};
use zeroize::Zeroizing;

#[derive(Clone)]
struct AppVault(Arc<Mutex<Vault>>);
/// Location of the unencrypted appearance preferences file.
struct AppSettings(PathBuf);
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    exists: bool,
    unlocked: bool,
    vault_path: String,
}

// Detect inaccessible/secure input desktops, including the Windows lock screen.
#[cfg(windows)]
fn desktop_locked() -> bool {
    use std::ffi::c_void;
    #[link(name = "user32")]
    extern "system" {
        fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> *mut c_void;
        fn GetUserObjectInformationW(
            handle: *mut c_void,
            index: i32,
            info: *mut c_void,
            len: u32,
            needed: *mut u32,
        ) -> i32;
        fn CloseDesktop(handle: *mut c_void) -> i32;
    }
    unsafe {
        let desktop = OpenInputDesktop(0, 0, 1);
        if desktop.is_null() {
            return true;
        }
        let mut name = [0u16; 128];
        let mut needed = 0;
        let ok = GetUserObjectInformationW(desktop, 2, name.as_mut_ptr().cast(), 256, &mut needed);
        CloseDesktop(desktop);
        if ok == 0 {
            return true;
        }
        let len = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        !String::from_utf16_lossy(&name[..len]).eq_ignore_ascii_case("Default")
    }
}
#[cfg(not(windows))]
fn desktop_locked() -> bool {
    false
}

async fn work<T, F>(state: &AppVault, task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&mut Vault) -> Result<T, String> + Send + 'static,
{
    let state = state.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut vault = state
            .0
            .lock()
            .map_err(|_| "Vault service unavailable. Restart the app.")?;
        if desktop_locked() {
            vault.lock();
            return Err("Unlock Windows before accessing your vault.".into());
        }
        task(&mut vault)
    })
    .await
    .map_err(|_| "Vault operation failed. No plaintext backup was written.".to_string())?
}
#[tauri::command]
async fn vault_status(state: State<'_, AppVault>) -> Result<Status, String> {
    work(&state, |v| {
        Ok(Status {
            exists: v.exists(),
            unlocked: v.unlocked(),
            vault_path: v.path.to_string_lossy().into_owned(),
        })
    })
    .await
}
#[tauri::command]
async fn create_vault(state: State<'_, AppVault>, passphrase: String) -> Result<Created, String> {
    let passphrase = Zeroizing::new(passphrase);
    work(&state, move |v| v.create(&passphrase)).await
}
#[tauri::command]
async fn unlock_vault(state: State<'_, AppVault>, passphrase: String) -> Result<Inventory, String> {
    let passphrase = Zeroizing::new(passphrase);
    work(&state, move |v| v.unlock(&passphrase)).await
}
#[tauri::command]
async fn recover_vault(
    state: State<'_, AppVault>,
    recovery_key: String,
    new_passphrase: String,
) -> Result<Inventory, String> {
    let recovery_key = Zeroizing::new(recovery_key);
    let new_passphrase = Zeroizing::new(new_passphrase);
    work(&state, move |v| v.recover(&recovery_key, &new_passphrase)).await
}
#[tauri::command]
async fn save_inventory(
    state: State<'_, AppVault>,
    inventory: Inventory,
) -> Result<Inventory, String> {
    work(&state, move |v| v.save(&inventory)).await
}
#[tauri::command]
async fn journal_event(
    state: State<'_, AppVault>,
    request: journal::Request,
) -> Result<Inventory, String> {
    work(&state, move |v| v.journal(request)).await
}
#[tauri::command]
async fn load_photo(state: State<'_, AppVault>, record_id: String) -> Result<String, String> {
    work(&state, move |v| v.photo(&record_id)).await
}
#[tauri::command]
async fn lock_vault(state: State<'_, AppVault>) -> Result<(), String> {
    // Waiting for the vault mutex can take seconds while key derivation or a backup
    // runs; do it on a blocking thread instead of stalling an async runtime worker.
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        state
            .0
            .lock()
            .map_err(|_| "Vault service unavailable.".to_string())?
            .lock();
        Ok(())
    })
    .await
    .map_err(|_| "Vault service unavailable.".to_string())?
}
#[tauri::command]
async fn touch_vault(state: State<'_, AppVault>) -> Result<(), String> {
    work(&state, |v| v.touch()).await
}
#[tauri::command]
async fn change_passphrase(
    state: State<'_, AppVault>,
    old_passphrase: String,
    new_passphrase: String,
) -> Result<(), String> {
    let old_passphrase = Zeroizing::new(old_passphrase);
    let new_passphrase = Zeroizing::new(new_passphrase);
    work(&state, move |v| {
        v.change_password(&old_passphrase, &new_passphrase)
    })
    .await
}
#[tauri::command]
async fn export_backup(state: State<'_, AppVault>) -> Result<bool, String> {
    let path = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("Save encrypted Armory backup")
            .add_filter("Encrypted Armory vault", &["armory"])
            .set_file_name("Armory-backup.armory")
            .save_file()
    })
    .await
    .map_err(|_| "Could not open backup dialog.")?;
    match path {
        Some(path) => work(&state, move |v| v.export(&path).map(|_| true)).await,
        None => Ok(false),
    }
}
#[tauri::command]
async fn restore_backup(
    state: State<'_, AppVault>,
    credential: String,
    recovery_mode: bool,
    new_passphrase: String,
) -> Result<Option<Inventory>, String> {
    let credential = Zeroizing::new(credential);
    let new_passphrase = Zeroizing::new(new_passphrase);
    let path = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("Restore encrypted vault (replaces current inventory)")
            .add_filter(
                "Armory encrypted vault or previous snapshot",
                &["armory", "previous"],
            )
            .pick_file()
    })
    .await
    .map_err(|_| "Could not open restore dialog.")?;
    match path {
        Some(path) => {
            work(&state, move |v| {
                v.restore(&path, &credential, recovery_mode, &new_passphrase)
                    .map(Some)
            })
            .await
        }
        None => Ok(None),
    }
}

#[tauri::command]
async fn get_settings(settings: State<'_, AppSettings>) -> Result<settings::Settings, String> {
    let path = settings.0.clone();
    tauri::async_runtime::spawn_blocking(move || settings::Settings::load(&path))
        .await
        .map_err(|_| "Could not read settings.".to_string())
}
#[tauri::command]
async fn save_settings(
    state: State<'_, AppVault>,
    settings: State<'_, AppSettings>,
    value: settings::Settings,
) -> Result<settings::Settings, String> {
    // Only an unlocked session may change preferences.
    work(&state, |v| v.touch()).await?;
    let path = settings.0.clone();
    tauri::async_runtime::spawn_blocking(move || value.save(&path).map(|_| value))
        .await
        .map_err(|_| "Could not save settings.".to_string())?
}

#[tauri::command]
async fn pick_document(state: State<'_, AppVault>) -> Result<Option<features::Document>, String> {
    work(&state, |v| v.touch()).await?;
    let path = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("Attach document — encrypted when the record is saved")
            .add_filter(
                "Documents (up to 8 MB)",
                &["pdf", "png", "jpg", "jpeg", "txt", "docx"],
            )
            .pick_file()
    })
    .await
    .map_err(|_| "Could not open the document picker.")?;
    match path {
        Some(path) => {
            work(&state, move |v| {
                v.touch()?;
                features::read_document(&path).map(Some)
            })
            .await
        }
        None => Ok(None),
    }
}
#[tauri::command]
async fn export_document(
    state: State<'_, AppVault>,
    record_id: String,
    document_id: String,
) -> Result<bool, String> {
    let rid = record_id.clone();
    let did = document_id.clone();
    // Read only the filename here; the contents are decrypted once, when exporting.
    let name = work(&state, move |v| v.document_name(&rid, &did)).await?;
    let path = tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_title("Export decrypted document — this copy is NOT encrypted")
            .set_file_name(&name)
            .save_file()
    })
    .await
    .map_err(|_| "Could not open the document export dialog.")?;
    match path {
        Some(path) => {
            work(&state, move |v| {
                v.export_document(&record_id, &document_id, &path)
                    .map(|_| true)
            })
            .await
        }
        None => Ok(false),
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .setup(|app| {
            let folder: PathBuf = app.path().app_local_data_dir()?;
            app.manage(AppSettings(folder.join("settings.json")));
            let path = folder.join("vault.armory");
            let state = AppVault(Arc::new(Mutex::new(Vault::new(path))));
            app.manage(state.clone());
            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(2));
                if let Ok(mut vault) = state.0.lock() {
                    vault.expire();
                    if desktop_locked() {
                        vault.lock();
                    }
                    // Emit even for timeout, so the UI also removes decrypted data.
                    if vault.take_lock_notification() {
                        let _ = handle.emit("vault-locked", ());
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            vault_status,
            create_vault,
            unlock_vault,
            recover_vault,
            save_inventory,
            journal_event,
            load_photo,
            lock_vault,
            touch_vault,
            change_passphrase,
            export_backup,
            restore_backup,
            pick_document,
            export_document,
            get_settings,
            save_settings
        ])
        .run(tauri::generate_context!())
        .expect("Could not start Armory");
}
