//! Appearance and layout preferences. Stored unencrypted beside the vault because the
//! lock screen uses them, so they must never contain inventory data or search text:
//! every field is a fixed choice or a `#rrggbb` color, validated on load and save.
use serde::{Deserialize, Serialize};
use std::{fs, io::Read, path::Path};

type Result<T> = std::result::Result<T, String>;
const MAX_FILE: u64 = 4096;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: String,
    pub accent: String,
    pub background: String,
    pub background_color: String,
    pub text_size: String,
    pub density: String,
    pub corners: String,
    pub sidebar: String,
    pub card_size: String,
    pub default_view: String,
    pub start_page: String,
    pub show_stats: bool,
    pub motion: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "graphite".into(),
            accent: "#66e1dc".into(),
            background: "glow".into(),
            background_color: String::new(),
            text_size: "100".into(),
            density: "comfortable".into(),
            corners: "rounded".into(),
            sidebar: "left".into(),
            card_size: "standard".into(),
            default_view: "cards".into(),
            start_page: "firearms".into(),
            show_stats: true,
            motion: "system".into(),
        }
    }
}

fn color(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

fn one_of(value: &str, allowed: &[&str]) -> bool {
    allowed.contains(&value)
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        let ok = one_of(
            &self.theme,
            &["graphite", "midnight", "slate", "light", "contrast"],
        ) && color(&self.accent)
            && one_of(
                &self.background,
                &["glow", "solid", "gradient", "grid", "dots"],
            )
            && (self.background_color.is_empty() || color(&self.background_color))
            && one_of(&self.text_size, &["90", "100", "112", "125"])
            && one_of(&self.density, &["comfortable", "compact"])
            && one_of(&self.corners, &["rounded", "sharp"])
            && one_of(&self.sidebar, &["left", "right"])
            && one_of(&self.card_size, &["compact", "standard", "large"])
            && one_of(&self.default_view, &["cards", "table"])
            && one_of(
                &self.start_page,
                &["firearms", "ammunition", "optics", "accessories", "journal"],
            )
            && one_of(&self.motion, &["system", "reduce"]);
        if ok {
            Ok(())
        } else {
            Err("Invalid appearance setting.".into())
        }
    }

    /// Reads saved settings. A missing, oversized, or invalid file yields the defaults
    /// so that a damaged preferences file can never block unlocking the vault.
    pub fn load(path: &Path) -> Self {
        let mut bytes = Vec::new();
        let read = fs::File::open(path)
            .and_then(|file| file.take(MAX_FILE + 1).read_to_end(&mut bytes))
            .is_ok();
        if !read || bytes.len() as u64 > MAX_FILE {
            return Self::default();
        }
        serde_json::from_slice::<Self>(&bytes)
            .ok()
            .filter(|s| s.validate().is_ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|_| "Could not create the settings folder.")?;
        }
        let bytes = serde_json::to_vec_pretty(self).map_err(|_| "Could not encode settings.")?;
        crate::vault::atomic_write(path, &bytes)
            .map_err(|_| "Could not save settings. Check disk space and folder access.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_defaults_and_rejects_invalid_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(Settings::load(&path), Settings::default());
        let custom = Settings {
            theme: "light".into(),
            accent: "#ff8800".into(),
            background: "grid".into(),
            background_color: "#101010".into(),
            sidebar: "right".into(),
            show_stats: false,
            ..Settings::default()
        };
        custom.save(&path).unwrap();
        assert_eq!(Settings::load(&path), custom);
        for bad in [
            Settings {
                accent: "red".into(),
                ..Settings::default()
            },
            Settings {
                accent: "#12345g".into(),
                ..Settings::default()
            },
            Settings {
                theme: "url(javascript:alert(1))".into(),
                ..Settings::default()
            },
            Settings {
                background_color: "#fff".into(),
                ..Settings::default()
            },
            Settings {
                text_size: "300".into(),
                ..Settings::default()
            },
        ] {
            assert!(bad.save(&path).is_err());
        }
        assert_eq!(Settings::load(&path), custom);
        fs::write(&path, br#"{"theme":"light","accent":"not a color"}"#).unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        fs::write(&path, br#"{"theme":"midnight"}"#).unwrap();
        assert_eq!(Settings::load(&path).theme, "midnight");
        fs::write(&path, vec![b' '; 5000]).unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
    }
}
