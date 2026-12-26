//! Phones have no folders to watch (see watch.rs for the desktop): the photo library and online
//! drives are looked at again when Picaluma comes to the front.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::AppHandle;

pub type Known = Mutex<HashMap<PathBuf, i64>>;

pub fn refresh(_app: &AppHandle, _roots: &[String]) {}
pub fn note(_known: &Known, _dir: &Path) {}
pub fn note_scanned(_app: &AppHandle, _dir: &Path) {}
pub fn set_listing(_app: &AppHandle, _on: bool) {}
