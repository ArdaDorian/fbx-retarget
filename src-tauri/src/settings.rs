//! What the app remembers: the mannequin, the output folder and the root motion mode.

use retarget_core::batch::Target;
use retarget_core::retarget::RootMotion;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Name of the mannequin file as the user chose it. The app keeps its own copy.
    pub target_name: Option<String>,
    pub output: Option<PathBuf>,
    pub root_motion: RootMotion,
}

fn data_file(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    let folder = app.path().app_data_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&folder).map_err(|e| format!("cannot create {}: {e}", folder.display()))?;
    Ok(folder.join(name))
}

/// Writes next to the file first, so a crash never leaves half of it.
fn replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp = path.with_extension("tmp");
    let write = || -> io::Result<()> {
        fs::write(&temp, bytes)?;
        fs::rename(&temp, path)
    };
    write().map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Missing or damaged settings are the defaults.
pub fn load(app: &AppHandle) -> Result<Settings, String> {
    let text = fs::read_to_string(data_file(app, "settings.json")?).unwrap_or_default();
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

pub fn change(app: &AppHandle, edit: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let mut settings = load(app)?;
    edit(&mut settings);
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    replace(&data_file(app, "settings.json")?, text.as_bytes())
}

pub fn target_path(app: &AppHandle) -> Result<PathBuf, String> {
    data_file(app, "target.fbx")
}

/// Checks the mannequin before keeping a copy, so it works after the original has moved.
pub fn store_target(app: &AppHandle, path: &Path) -> Result<Target, String> {
    let target = Target::open(path).map_err(|e| e.to_string())?;
    let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    replace(&target_path(app)?, &bytes)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    change(app, |settings| settings.target_name = Some(name.into()))?;
    Ok(target)
}
