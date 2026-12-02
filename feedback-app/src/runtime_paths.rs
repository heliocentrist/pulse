//! Runtime discovery supports source builds and locally configured Mac app bundles.
use std::path::{Path, PathBuf};
fn is_project(path: &Path) -> bool {
    path.join("feedback-app/scripts/agent.py").is_file()
}
fn configured_project(exe: &Path) -> Option<PathBuf> {
    let path = exe.parent()?.parent()?.join("Resources/pulse-runtime.json");
    let value: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some(PathBuf::from(value["project"].as_str()?))
}
fn discover(explicit: Option<PathBuf>, exe: &Path, manifest: &Path) -> Result<PathBuf, String> {
    if let Some(path) = explicit.or_else(|| configured_project(exe)) {
        return if path.is_absolute() && is_project(&path) {
            Ok(path)
        } else {
            Err("Pulse's configured project is unavailable. Run setup-macos.sh again or set PULSE_PROJECT_DIR to the repository.".into())
        };
    }
    exe.ancestors()
        .chain(manifest.ancestors())
        .find(|p| is_project(p))
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            "Pulse cannot find its workers. Set PULSE_PROJECT_DIR or run setup-macos.sh.".into()
        })
}
pub fn project() -> PathBuf {
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        discover(
            std::env::var_os("PULSE_PROJECT_DIR").map(PathBuf::from),
            &std::env::current_exe().unwrap_or_default(),
            Path::new(env!("CARGO_MANIFEST_DIR")),
        )
        .unwrap_or_else(|e| panic!("{e}"))
    })
    .clone()
}
pub fn python(project: &Path) -> PathBuf {
    std::env::var_os("PULSE_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| project.join(python_relative(cfg!(windows))))
}
fn python_relative(windows: bool) -> &'static str {
    if windows {
        ".venv/Scripts/python.exe"
    } else {
        ".venv/bin/python"
    }
}
pub fn sessions() -> &'static str {
    if cfg!(feature = "guided-review") {
        ".pulse/guided-review-sessions"
    } else {
        ".pulse/review-sessions"
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interpreter_layout_matches_the_host() {
        assert_eq!(python_relative(true), ".venv/Scripts/python.exe");
        assert_eq!(python_relative(false), ".venv/bin/python");
    }
    #[test]
    fn explicit_missing_root_does_not_fall_back() {
        let missing = std::env::temp_dir().join(format!("missing-pulse-{}", crate::model::now()));
        assert!(discover(
            Some(missing),
            Path::new(""),
            Path::new(env!("CARGO_MANIFEST_DIR"))
        )
        .is_err());
    }
    #[test]
    fn copied_bundle_uses_runtime_configuration() {
        let temp = std::env::temp_dir().join(format!(
            "pulse-runtime-{}-{}",
            std::process::id(),
            crate::model::now()
        ));
        let repo = temp.join("checkout");
        std::fs::create_dir_all(repo.join("feedback-app/scripts")).unwrap();
        std::fs::write(repo.join("feedback-app/scripts/agent.py"), "# fixture").unwrap();
        let exe = temp.join("Pulse.app/Contents/MacOS/pulse-review");
        let config = temp.join("Pulse.app/Contents/Resources/pulse-runtime.json");
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(
            config,
            serde_json::to_vec(&serde_json::json!({"project":repo})).unwrap(),
        )
        .unwrap();
        assert_eq!(discover(None, &exe, Path::new("missing")).unwrap(), repo);
        std::fs::remove_dir_all(temp).unwrap();
    }
}
