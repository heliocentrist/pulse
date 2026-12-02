//! Shared runtime paths; each deliverable owns its build and session namespace.
use std::path::PathBuf;
pub fn project()->PathBuf{
    let manifest=PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let parent=manifest.parent().expect("Pulse package directory");
    if cfg!(feature="guided-review"){parent.parent().expect("Pulse repository directory").to_path_buf()}else{parent.to_path_buf()}
}
pub fn sessions()-> &'static str {
    if cfg!(feature="guided-review"){".pulse/guided-review-sessions"}else{".pulse/review-sessions"}
}