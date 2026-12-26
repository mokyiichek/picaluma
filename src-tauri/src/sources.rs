//! Phones: keeps the library in step with the photo library and Dropbox, and hands out their
//! thumbnails and pictures. `remote.rs` has the shared library side.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::dropbox::{self, Dropbox, Fail};
use crate::remote::{self, DROPBOX, PHONE};
use crate::scanner::ScanProgress;
use crate::{phone, thumbs, AppState};

/// The UI reloads the library at most this often while pictures stream in.
const EVENT_GAP: Duration = Duration::from_millis(750);
/// Edge of the picture shown full screen, and of the one fetched when it's zoomed.
const SCREEN_EDGE: u32 = 2048;
const ZOOM_EDGE: u32 = 6000;
/// Pictures fetched from online drives, and thumbnails, are kept up to these sizes, the oldest
/// going first. A phone has little room: all the thumbnails of a big library take gigabytes.
const KEEP_PICTURES: u64 = 600 << 20;
const KEEP_THUMBS: u64 = 500 << 20;

fn err<E: std::fmt::Display>(e: E) -> String {
  e.to_string()
}

// ---------------------------------------------------------------------------------------------
// Keeping in step
// ---------------------------------------------------------------------------------------------

/// A Dropbox folder the user added, and how far its listing has got.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DriveFolder {
  path: String,
  name: String,
  #[serde(default)]
  cursor: Option<String>,
}

fn drive_folders(conn: &Connection) -> Vec<DriveFolder> {
  let text: Option<String> = conn.query_row("SELECT value FROM meta WHERE key = 'dropbox_folders'", [], |r| r.get(0)).ok();
  text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_drive_folders(conn: &Connection, list: &[DriveFolder]) -> Result<(), String> {
  let text = serde_json::to_string(list).map_err(err)?;
  conn.execute("INSERT OR REPLACE INTO meta(key, value) VALUES ('dropbox_folders', ?1)", [text]).map(|_| ()).map_err(err)
}

struct Teller<'a> {
  app: &'a AppHandle,
  last: Instant,
  /// Something changed, so the UI has to load the library again.
  any: bool,
}

impl Teller<'_> {
  fn changed(&mut self, found: usize, current: &str) {
    self.any = true;
    if self.last.elapsed() < EVENT_GAP {
      return;
    }
    self.last = Instant::now();
    let _ = self.app.emit("library-changed", ());
    let progress = ScanProgress { scanning: true, phase: "listing".into(), photos_found: found as u64, current: current.into(), ..Default::default() };
    let _ = self.app.emit("scan-progress", progress);
  }
}

/// Looks at every source again, in the background. Asked while it runs, it goes round once more.
pub fn refresh(app: AppHandle) {
  let state = app.state::<AppState>();
  if state.scanning.swap(true, Ordering::SeqCst) {
    state.rescan_requested.store(true, Ordering::SeqCst);
    return;
  }
  std::thread::spawn(move || {
    let state = app.state::<AppState>();
    let mut any = false;
    loop {
      state.rescan_requested.store(false, Ordering::SeqCst);
      // Emits at once the first time, so the newest pictures appear straight away.
      let mut tell = Teller { app: &app, last: Instant::now().checked_sub(EVENT_GAP).unwrap_or_else(Instant::now), any: false };
      read_phone(&state, &mut tell);
      read_dropbox(&state, &mut tell);
      any |= tell.any;
      if !state.rescan_requested.load(Ordering::SeqCst) {
        break;
      }
    }
    state.scanning.store(false, Ordering::SeqCst);
    let _ = app.emit("scan-progress", ScanProgress::default());
    if any {
      let _ = app.emit("library-changed", ());
    }
    thumbs::spawn_warmer(app.clone());
  });
}

/// How far the phone's change history was read, after "all " or "some " (the access it was read with).
const PHONE_MARK: &str = "phone_mark";

/// The first time reads the whole photo library; afterwards only what its change history lists,
/// because going through half a million pictures takes half a minute.
fn read_phone(state: &AppState, tell: &mut Teller) {
  let access = phone::access();
  if !matches!(access, "all" | "some") {
    return;
  }
  let started = Instant::now();
  let (mark, known) = {
    let conn = state.db.lock().unwrap();
    let mark: Option<String> = conn.query_row("SELECT value FROM meta WHERE key = ?1", [PHONE_MARK], |r| r.get(0)).ok();
    (mark, remote::count(&conn, PHONE).unwrap_or(0))
  };
  // Taken before reading, so a picture arriving meanwhile is read next time.
  let now = phone::history_mark();
  // With only some pictures allowed, choosing others isn't a change of the photo library.
  let since = mark.as_deref().filter(|_| access == "all").and_then(|m| m.strip_prefix("all "));
  let result = (|| {
    if let Some((items, gone)) = since.and_then(|m| phone::changes_since(m, 5000)) {
      let mut conn = state.db.lock().unwrap();
      return Ok(remote::put(&mut conn, &items, false)? + remote::remove(&mut conn, &gone)?);
    }
    if known == 0 {
      // The newest pictures at once, while the rest is still being read.
      remote::put(&mut state.db.lock().unwrap(), &phone::list(500), false)?;
      tell.changed(500, "iPhone");
    }
    let items = phone::list(0);
    log::info!("photo library: {} pictures listed in {:?}", items.len(), started.elapsed());
    remote::replace_all(&state.db, PHONE, &items, false, |n| tell.changed(n, "iPhone")).map(|(changed, gone)| changed + gone)
  })();
  match result {
    Ok(changed) => {
      tell.any |= changed > 0;
      log::info!("photo library: {changed} changed, read in {:?}", started.elapsed());
      if let Some(now) = now {
        let _ = state.db.lock().unwrap().execute("INSERT OR REPLACE INTO meta(key, value) VALUES (?1, ?2)", [PHONE_MARK, &format!("{access} {now}")]);
      }
    }
    Err(e) => log::error!("photo library: {e}"),
  }
}

fn read_dropbox(state: &AppState, tell: &mut Teller) {
  let Some(d) = dropbox::get().filter(|d| d.signed_in()) else { return };
  let folders = drive_folders(&state.db.lock().unwrap());
  let mut found = 0;
  for f in folders {
    if let Err(e) = read_drive_folder(state, &d, &f, &mut found, tell) {
      log::warn!("dropbox: {e}");
      if e == Fail::SignedOut {
        let _ = tell.app.emit("drive-changed", ());
        return;
      }
    }
  }
}

/// Reads on from where the folder's listing got to. The position is saved with every page, so a
/// big folder carries on after the app was closed.
fn read_drive_folder(state: &AppState, d: &Dropbox, f: &DriveFolder, found: &mut usize, tell: &mut Teller) -> Result<(), Fail> {
  let other = |e: rusqlite::Error| Fail::Other(e.to_string());
  let mut cursor = f.cursor.clone();
  // Listing afresh over known pictures: what isn't seen again is gone from Dropbox.
  let mut afresh: Option<std::collections::HashSet<String>> = None;
  loop {
    let page = match d.page(&f.path, cursor.as_deref()) {
      Err(Fail::Reset) if afresh.is_none() => {
        cursor = None;
        afresh = Some(Default::default());
        continue;
      }
      p => p?,
    };
    *found += page.items.len();
    if let Some(seen) = &mut afresh {
      seen.extend(page.items.iter().map(|i| i.path.clone()));
    }
    {
      let mut conn = state.db.lock().unwrap();
      // The folder may have been taken out meanwhile.
      let mut list = drive_folders(&conn);
      let Some(mine) = list.iter_mut().find(|x| x.path == f.path) else { return Ok(()) };
      remote::remove(&mut conn, &page.deleted).map_err(other)?;
      remote::put(&mut conn, &page.items, true).map_err(other)?;
      if afresh.is_none() || !page.more {
        mine.cursor = Some(page.cursor.clone());
        save_drive_folders(&conn, &list).map_err(Fail::Other)?;
      }
    }
    if !page.items.is_empty() || !page.deleted.is_empty() {
      tell.changed(*found, &f.name);
    }
    if !page.more {
      break;
    }
    cursor = Some(page.cursor);
  }
  if let Some(seen) = afresh {
    let base = format!("{DROPBOX}{}", f.path);
    let mut conn = state.db.lock().unwrap();
    let gone: Vec<String> = {
      let mut stmt = conn.prepare("SELECT path FROM photos WHERE path >= ?1 AND path < ?2").map_err(other)?;
      let rows = stmt.query_map([format!("{base}/"), format!("{base}0")], |r| r.get::<_, String>(0)).map_err(other)?;
      rows.filter_map(Result::ok).filter(|p| !seen.contains(p)).collect()
    };
    tell.any |= remote::remove(&mut conn, &gone).map_err(other)? > 0;
  }
  Ok(())
}

// ---------------------------------------------------------------------------------------------
// Thumbnails and pictures
// ---------------------------------------------------------------------------------------------

/// The path in Dropbox ("/trips/img.jpg") of a library path.
fn in_dropbox(path: &str) -> Option<&str> {
  path.strip_prefix(DROPBOX)
}

/// A Dropbox thumbnail: asked for together with the others on screen.
pub fn drive_thumb(app: &AppHandle, path: &str, mtime: i64, done: impl FnOnce(Result<Vec<u8>, String>) + Send + 'static) {
  let (Some(d), Some(p)) = (dropbox::get(), in_dropbox(path)) else { return done(Err("not signed in to Dropbox".into())) };
  let (app, path) = (app.clone(), path.to_string());
  d.thumb(
    p.to_string(),
    Box::new(move |r| match r {
      Err(e) if e.contains("unsupported") && !crate::formats::is_document_or_movie(&path) => {
        // A format Dropbox can't draw (HEIC, RAW): from the picture itself, on a thumbnail thread
        // so the other thumbnails don't wait for the download.
        let state = app.state::<AppState>();
        let dir = state.thumb_dir.clone();
        state.thumbs.push(move || done(local_copy(&dir, &path, mtime).and_then(|f| thumbs::thumb_of_file(&f))));
      }
      r => done(r),
    }),
  );
}

fn kept(dir: &Path, path: &str, mtime: i64, ext: &str) -> PathBuf {
  thumbs::cache_path(&dir.join("online"), path, mtime).with_extension(ext)
}

/// A drive's file on this phone, fetched once.
fn local_copy(dir: &Path, path: &str, mtime: i64) -> Result<String, String> {
  let ext = path.rsplit('.').next().unwrap_or("jpg");
  let file = kept(dir, path, mtime, ext);
  if !file.exists() {
    let d = dropbox::get().ok_or("not signed in to Dropbox")?;
    let bytes = d.original(in_dropbox(path).ok_or("not a Dropbox picture")?).map_err(err)?;
    keep(&file, &bytes)?;
  }
  Ok(file.to_string_lossy().into_owned())
}

/// Written beside its place and moved there, so a half-written picture is never shown.
fn keep(file: &Path, bytes: &[u8]) -> Result<(), String> {
  static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
  let dir = file.parent().ok_or("no folder")?;
  std::fs::create_dir_all(dir).map_err(err)?;
  let part = file.with_extension(format!("part{}", N.fetch_add(1, Ordering::Relaxed)));
  std::fs::write(&part, bytes).map_err(err)?;
  std::fs::rename(&part, file).map_err(err)
}

/// A JPEG for the viewer: screen size, or (`zoom`) with all the detail there is.
pub fn picture(dir: &Path, path: &str, mtime: i64, zoom: bool) -> Result<Vec<u8>, String> {
  if path.starts_with(PHONE) {
    return phone::picture(path, if zoom { ZOOM_EDGE } else { SCREEN_EDGE }, 0.9);
  }
  if !zoom {
    let file = kept(dir, path, mtime, "screen.jpg");
    if let Ok(b) = std::fs::read(&file) {
      return Ok(b);
    }
    let d = dropbox::get().ok_or("not signed in to Dropbox")?;
    if let Ok(b) = d.screen_picture(in_dropbox(path).ok_or("not a Dropbox picture")?) {
      let _ = keep(&file, &b);
      return Ok(b);
    }
  }
  thumbs::picture_of_file(dir, &local_copy(dir, path, mtime)?, mtime)
}

/// The oldest fetched pictures and thumbnails go when they take up too much of the phone.
pub fn tidy(dir: &Path) {
  // Thumbnails from before they were 512 pixels are made again.
  let mark = dir.join("size-512");
  if !mark.exists() {
    tidy_folder(dir, 0);
    let _ = std::fs::write(&mark, "");
  }
  tidy_folder(&dir.join("online"), KEEP_PICTURES);
  tidy_folder(dir, KEEP_THUMBS);
}

/// `dir` has the cache's two-letter folders with the files in them.
fn tidy_folder(dir: &Path, most: u64) {
  let mut files = Vec::new();
  for sub in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|d| d.file_name().len() == 2) {
    for f in std::fs::read_dir(sub.path()).into_iter().flatten().flatten() {
      if let Ok(m) = f.metadata() {
        files.push((m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), f.path()));
      }
    }
  }
  let mut total: u64 = files.iter().map(|f| f.1).sum();
  files.sort();
  for (_, size, path) in files {
    if total <= most {
      break;
    }
    if std::fs::remove_file(path).is_ok() {
      total -= size;
    }
  }
}

// ---------------------------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------------------------

#[tauri::command(async)]
pub fn phone_access() -> &'static str {
  phone::access()
}

/// Asks to see the phone's pictures (the system's own question), then reads them.
#[tauri::command(async)]
pub fn phone_ask(app: AppHandle) -> &'static str {
  let answer = phone::ask();
  if matches!(answer, "all" | "some") {
    refresh(app);
  }
  answer
}

#[tauri::command(async)]
pub fn sources_refresh(app: AppHandle) {
  refresh(app);
}

/// Where a movie plays from: a drive's own streaming address, or None for the phone's movies
/// (served like the desktop's).
#[tauri::command(async)]
pub fn media_url(state: State<'_, AppState>, id: i64) -> Result<Option<String>, String> {
  let path: String = crate::db::read(&state, |c| c.query_row("SELECT path FROM photos WHERE id = ?1", [id], |r| r.get(0))).map_err(err)?;
  match in_dropbox(&path) {
    Some(p) => dropbox::get().ok_or("not signed in to Dropbox")?.stream_url(p).map(Some).map_err(err),
    None => Ok(None),
  }
}

/// The name a phone picture's file has ("IMG_1234.HEIC"), for Properties.
#[tauri::command(async)]
pub fn original_name(state: State<'_, AppState>, id: i64) -> Option<String> {
  let path: String = crate::db::read(&state, |c| c.query_row("SELECT path FROM photos WHERE id = ?1", [id], |r| r.get(0))).ok()?;
  path.starts_with(PHONE).then(|| phone::file_name(&path)).flatten()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveStatus {
  /// This build has a Dropbox key.
  available: bool,
  signed_in: bool,
  account: String,
  folders: Vec<DriveFolder>,
}

#[tauri::command(async)]
pub fn drive_status(state: State<'_, AppState>) -> Result<DriveStatus, String> {
  let d = dropbox::get();
  let conn = state.db.lock().map_err(err)?;
  let account = conn.query_row("SELECT value FROM meta WHERE key = 'dropbox_account'", [], |r| r.get(0)).unwrap_or_default();
  Ok(DriveStatus { available: d.is_some(), signed_in: d.is_some_and(|d| d.signed_in()), account, folders: drive_folders(&conn) })
}

/// The page to sign in on; the browser comes back through `signed_in_from`.
#[tauri::command(async)]
pub fn drive_sign_in() -> Result<String, String> {
  dropbox::get().ok_or("this build of Picaluma has no Dropbox key")?.sign_in_url()
}

/// The browser returned to Picaluma after signing in.
pub fn signed_in_from(app: &AppHandle, url: &str) {
  let Some(d) = dropbox::get().filter(|_| url.starts_with("db-")) else { return };
  let (app, url) = (app.clone(), url.to_string());
  std::thread::spawn(move || {
    let result = d.finish_sign_in(&url).and_then(|key| secret::save(&app, Some(&key)));
    if let Err(e) = &result {
      log::warn!("dropbox sign-in: {e}");
    } else if let Ok(name) = d.account() {
      let state = app.state::<AppState>();
      let conn = state.db.lock().unwrap();
      let _ = conn.execute("INSERT OR REPLACE INTO meta(key, value) VALUES ('dropbox_account', ?1)", [name]);
    }
    let _ = app.emit("drive-changed", result.err());
  });
}

#[tauri::command(async)]
pub fn drive_sign_out(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
  if let Some(d) = dropbox::get() {
    d.sign_out();
  }
  secret::save(&app, None)?;
  let mut conn = state.db.lock().map_err(err)?;
  save_drive_folders(&conn, &[])?;
  conn.execute("DELETE FROM meta WHERE key = 'dropbox_account'", []).map_err(err)?;
  remote::remove(&mut conn, &[DROPBOX.to_string()]).map_err(err)?;
  drop(conn);
  let _ = app.emit("library-changed", ());
  Ok(())
}

#[derive(Serialize)]
pub struct DriveDir {
  path: String,
  name: String,
}

#[tauri::command(async)]
pub fn drive_dirs(path: String) -> Result<Vec<DriveDir>, String> {
  let d = dropbox::get().ok_or("this build of Picaluma has no Dropbox key")?;
  Ok(d.folders(&path).map_err(err)?.into_iter().map(|(path, name)| DriveDir { path, name }).collect())
}

/// Shows a Dropbox folder (and everything below it) in Picaluma.
#[tauri::command(async)]
pub fn drive_add(app: AppHandle, state: State<'_, AppState>, path: String, name: String) -> Result<(), String> {
  {
    let conn = state.db.lock().map_err(err)?;
    let mut list = drive_folders(&conn);
    let inside = |a: &str, b: &str| a == b || b.is_empty() || a.starts_with(&format!("{b}/"));
    if list.iter().any(|f| inside(&path, &f.path)) {
      return Ok(()); // already shown, as part of a folder above it
    }
    list.retain(|f| !inside(&f.path, &path));
    list.push(DriveFolder { path, name, cursor: None });
    save_drive_folders(&conn, &list)?;
  }
  refresh(app);
  Ok(())
}

/// Takes a Dropbox folder out of Picaluma. Nothing changes in Dropbox.
#[tauri::command(async)]
pub fn drive_remove(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<(), String> {
  {
    let mut conn = state.db.lock().map_err(err)?;
    let mut list = drive_folders(&conn);
    list.retain(|f| f.path != path);
    save_drive_folders(&conn, &list)?;
    remote::remove(&mut conn, &[format!("{DROPBOX}{path}")]).map_err(err)?;
  }
  let _ = app.emit("library-changed", ());
  Ok(())
}

/// Starts the sources at launch.
pub fn start(app: &AppHandle) {
  static STARTED: AtomicBool = AtomicBool::new(false);
  if STARTED.swap(true, Ordering::SeqCst) {
    return;
  }
  dropbox::open(|| secret::load(app));
  let dir = app.state::<AppState>().thumb_dir.clone();
  std::thread::spawn(move || tidy(&dir));
  refresh(app.clone());
}

/// The drive's sign-in: in the Keychain on iPhone.
#[cfg(target_os = "ios")]
mod secret {
  use security_framework::passwords;
  const SERVICE: &str = "com.mokyiichek.picaluma.dropbox";
  const ACCOUNT: &str = "sign-in";

  pub fn load(_app: &tauri::AppHandle) -> Option<String> {
    String::from_utf8(passwords::get_generic_password(SERVICE, ACCOUNT).ok()?).ok()
  }
  pub fn save(_app: &tauri::AppHandle, key: Option<&str>) -> Result<(), String> {
    match key {
      Some(k) => passwords::set_generic_password(SERVICE, ACCOUNT, k.as_bytes()).map_err(|e| e.to_string()),
      None => {
        let _ = passwords::delete_generic_password(SERVICE, ACCOUNT); // nothing saved is fine
        Ok(())
      }
    }
  }
}

/// Android: not kept between runs until the Android app stores it in the Keystore.
#[cfg(not(target_os = "ios"))]
mod secret {
  pub fn load(_app: &tauri::AppHandle) -> Option<String> {
    None
  }
  pub fn save(_app: &tauri::AppHandle, _key: Option<&str>) -> Result<(), String> {
    Ok(())
  }
}
