//! Explicit capture boundary. Missing targets fail closed; no desktop fallback.
use crate::{capture_settings::CaptureMode, model::now};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native: Option<NativeTarget>,
    pub mode: CaptureMode,
    pub title: String,
    #[serde(default)]
    pub hwnd: i64,
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub display: String,
    #[serde(default)]
    pub tab_id: i64,
    #[serde(default)]
    pub browser_id: String,
}
/// Native source identities never reinterpret a Windows HWND on another OS.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NativeTarget {
    MacosWindow { window_id: u32 },
    MacosDisplay { display_id: u32 },
}
pub fn root() -> PathBuf {
    crate::runtime_paths::project().join(".pulse")
}
pub fn load() -> Option<Target> {
    serde_json::from_slice(&fs::read(root().join("review-target.json")).ok()?).ok()
}
pub fn save(target: &Target) -> Result<(), String> {
    let dir = root();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let temp = dir.join("review-target.json.tmp");
    fs::write(&temp, serde_json::to_vec(target).unwrap()).map_err(|e| e.to_string())?;
    fs::rename(temp, dir.join("review-target.json")).map_err(|e| e.to_string())
}
#[allow(dead_code)] // Used by Windows browser-tab capture and shared contract tests.
pub fn browser() -> Option<serde_json::Value> {
    let bytes = fs::read(root().join("review-browser.json")).ok()?;
    if bytes.len() > 512 * 1024 {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    (now().saturating_sub(v["at_ms"].as_u64().unwrap_or(0)) < 3000
        && v["active"].as_bool() == Some(true))
    .then_some(v)
}
#[allow(dead_code)] // Used by Windows browser-tab capture and shared contract tests.
pub fn browser_matches(target: &Target, v: &serde_json::Value) -> bool {
    v["tab_id"].as_i64() == Some(target.tab_id)
        && v["browser_id"].as_str() == Some(target.browser_id.as_str())
        && v["active"].as_bool() == Some(true)
}
#[allow(dead_code)] // Used by Windows browser-tab capture.
pub fn request_tab() -> Result<serde_json::Value, String> {
    let target = load()
        .filter(|t| t.mode == CaptureMode::BrowserTab)
        .ok_or("Select a browser tab first")?;
    let before = browser()
        .filter(|v| browser_matches(&target, v))
        .ok_or("Selected tab is unavailable. Return to that tab; other tabs are not captured.")?;
    let request = now();
    fs::write(root().join("review-tab-request.json"),serde_json::to_vec(&serde_json::json!({"at_ms":request,"tab_id":target.tab_id,"browser_id":target.browser_id})).unwrap()).map_err(|e|e.to_string())?;
    for _ in 0..36 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        let path = root().join(format!("review-tab-frame-{request}.json"));
        if let Ok(bytes) = fs::read(&path) {
            if bytes.len() > 24 * 1024 * 1024 {
                continue;
            }
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                if value["request_ms"].as_u64() == Some(request) && browser_matches(&target, &value)
                {
                    let _ = fs::remove_file(&path);
                    if let Some(error) = value["error"].as_str() {
                        return Err(error.into());
                    }
                    return Ok(value);
                }
            }
        }
    }
    let _ = before;
    Err("The selected tab did not deliver a screenshot. Enable or reload the Pulse browser extension.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn another_tab_or_browser_is_never_accepted() {
        let t = Target {
            mode: CaptureMode::BrowserTab,
            tab_id: 7,
            browser_id: "a".into(),
            ..Default::default()
        };
        let mut v = serde_json::json!({"tab_id":7,"browser_id":"a","active":true});
        assert!(browser_matches(&t, &v));
        v["tab_id"] = 8.into();
        assert!(!browser_matches(&t, &v));
        v["tab_id"] = 7.into();
        v["browser_id"] = "b".into();
        assert!(!browser_matches(&t, &v));
        v["browser_id"] = "a".into();
        v["active"] = false.into();
        assert!(!browser_matches(&t, &v));
    }
}
