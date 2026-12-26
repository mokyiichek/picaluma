//! Android's photo library comes with the Android app (docs/MOBILE_PLAN.md, step 5).

use crate::remote::Item;

const LATER: &str = "the photo library isn't supported on this phone yet";

pub fn access() -> &'static str {
  "no"
}
pub fn ask() -> &'static str {
  "no"
}
pub fn list(_limit: usize) -> Vec<Item> {
  Vec::new()
}
pub fn history_mark() -> Option<String> {
  None
}
pub fn changes_since(_mark: &str, _most: usize) -> Option<(Vec<Item>, Vec<String>)> {
  None
}
pub fn picture(_path: &str, _edge: u32, _quality: f64) -> Result<Vec<u8>, String> {
  Err(LATER.into())
}
pub fn movie_file(_path: &str) -> Result<String, String> {
  Err(LATER.into())
}
pub fn file_name(_path: &str) -> Option<String> {
  None
}
