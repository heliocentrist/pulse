use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
    #[default]
    FullScreen,
    ActiveWindow,
    SelectedWindow,
    BrowserTab,
}
impl CaptureMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::FullScreen => "Full screen",
            Self::ActiveWindow => "Active window",
            Self::SelectedWindow => "Selected window",
            Self::BrowserTab => "Selected browser tab",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::FullScreen => "full_screen",
            Self::ActiveWindow => "active_window",
            Self::SelectedWindow => "selected_window",
            Self::BrowserTab => "browser_tab",
        }
    }
    pub fn parse(value: &str) -> Self {
        match value {
            "active_window" => Self::ActiveWindow,
            "selected_window" => Self::SelectedWindow,
            "browser_tab" => Self::BrowserTab,
            _ => Self::FullScreen,
        }
    }
}
pub fn load(project: &Path) -> CaptureMode {
    fs::read(project.join(".pulse/review-settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| serde_json::from_value(v["capture_mode"].clone()).ok())
        .unwrap_or_default()
}
pub fn save(project: &Path, mode: CaptureMode) -> Result<(), String> {
    save_value(project, "capture_mode", serde_json::to_value(mode).unwrap())
}
pub fn automatic(project: &Path) -> bool {
    fs::read(project.join(".pulse/review-settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v["automatic_capture"].as_bool())
        .unwrap_or(false)
}
pub fn buffered(project: &Path) -> bool {
    fs::read(project.join(".pulse/review-settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v["local_visual_buffer"].as_bool())
        .unwrap_or(true)
}
pub fn save_buffered(project: &Path, enabled: bool) -> Result<(), String> {
    save_value(project, "local_visual_buffer", enabled.into())
}
pub fn save_automatic(project: &Path, enabled: bool) -> Result<(), String> {
    save_value(project, "automatic_capture", enabled.into())
}
pub fn save_value(project: &Path, key: &str, setting: serde_json::Value) -> Result<(), String> {
    let path = project.join(".pulse/review-settings.json");
    let mut value = if path.exists() {
        serde_json::from_slice::<serde_json::Value>(&fs::read(&path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
    } else {
        serde_json::json!({})
    };
    let object = value
        .as_object_mut()
        .ok_or("Review settings must be an object")?;
    object.insert(key.into(), setting);
    fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, serde_json::to_vec_pretty(&value).unwrap()).map_err(|e| e.to_string())?;
    fs::rename(&temp, &path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_capture_scope_preserves_other_settings_and_survives_reload() {
        let dir = std::env::temp_dir().join(format!(
            "pulse-capture-settings-{}-{}",
            std::process::id(),
            crate::model::now()
        ));
        fs::create_dir_all(dir.join(".pulse")).unwrap();
        fs::write(
            dir.join(".pulse/review-settings.json"),
            r#"{"zdr":true,"organizer_model":"fixture","unrelated":{"keep":1}}"#,
        )
        .unwrap();
        save(&dir, CaptureMode::ActiveWindow).unwrap();
        assert!(!automatic(&dir));
        save_automatic(&dir, true).unwrap();
        assert!(automatic(&dir));
        assert_eq!(load(&dir), CaptureMode::ActiveWindow);
        let v: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join(".pulse/review-settings.json")).unwrap())
                .unwrap();
        assert_eq!(v["unrelated"]["keep"], 1);
        assert_eq!(v["zdr"], true);
        save(&dir, CaptureMode::FullScreen).unwrap();
        assert_eq!(load(&dir), CaptureMode::FullScreen);
        assert!(automatic(&dir));
        save_automatic(&dir, false).unwrap();
        assert!(!automatic(&dir));
        fs::remove_file(dir.join(".pulse/review-settings.json")).unwrap();
        fs::remove_dir(dir.join(".pulse")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
