use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use base64::Engine;
use rusqlite::params;
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::db;
use crate::scanner::{self, ScanProgress};
use crate::AppState;

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
  e.to_string()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderDto {
  id: i64,
  name: String,
  path: String,
  description: String,
  date_min: i64,
  date_max: i64,
  updated: i64,
  bytes: i64,
  /// Sort Folder By: "" (date taken), "modified", "name" or "size".
  sort: String,
  /// Sort Folder By › Reverse order.
  reverse: bool,
  /// Folder Properties: the date was set by hand (date_min/date_max hold it).
  date_set: bool,
  place: String,
  /// Slideshow music file ("" = none).
  music: String,
  photos: Vec<i64>,
  /// Changes whenever a picture in the folder is added, removed or changed on disk; part of the
  /// thumbnail address, so the web view never shows a cached thumbnail of an older file.
  stamp: u32,
  /// Has pictures added since the folder was last opened (shown in bold, as in Picasa).
  unseen: bool,
  /// Folder › Hide Folder: listed under Hidden Folders instead of with the others.
  hidden: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumDto {
  id: i64,
  name: String,
  description: String,
  created: i64,
  photos: Vec<i64>,
  /// Sort Album By: "" (as arranged), "date", "modified", "name" or "size".
  sort: String,
  /// Sort Album By › Reverse order.
  reverse: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
  folders: Vec<FolderDto>,
  albums: Vec<AlbumDto>,
  starred: Vec<i64>,
  geotagged: Vec<i64>,
  edits: Vec<(i64, String)>,
  total_photos: i64,
  library_id: String,
  /// Videos (shown with a play badge and opened in the player).
  videos: Vec<i64>,
  /// PDF documents (shown with a PDF badge and opened in the page viewer).
  pdfs: Vec<i64>,
  /// Word, Excel and PowerPoint files: id and kind (0 Word, 1 Excel, 2 PowerPoint).
  office: Vec<(i64, u8)>,
  /// Sound files: id and kind (0 MP3, 1 WAV, 2 MP4 and 3 MOV without a picture), shown with a
  /// wave icon and a badge.
  audio: Vec<(i64, u8)>,
  /// Picture › Hide: hidden pictures (shown with View › Hidden Pictures).
  hidden: Vec<i64>,
  /// Albums › Recently Updated: pictures whose file changed in the last 30 days.
  recent: Vec<i64>,
  /// Projects: the collages and movies made, newest first.
  projects: Vec<ProjectDto>,
  /// People albums, the photos with faces (Faces filter) and the number of unnamed faces.
  people: Vec<crate::people::PersonDto>,
  faced: Vec<i64>,
  unnamed: i64,
  /// Hidden Folders has a password (asked before they're shown).
  hidden_password: bool,
  /// Pictures with XMP metadata (keywords, caption, rating, people or Lightroom settings).
  xmp: Vec<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RootDto {
  path: String,
  excluded: bool,
  /// "always", "once" or "excluded" (Folder Manager).
  mode: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoDto {
  id: i64,
  folder_id: i64,
  folder_name: String,
  path: String,
  name: String,
  size: i64,
  mtime: i64,
  taken: Option<i64>,
  width: i64,
  height: i64,
  exif: Vec<(String, String)>,
  caption: String,
  starred: bool,
  edits: String,
  /// Picture › Adjust Date and Time moved `taken`.
  date_adjusted: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
  ids: Vec<i64>,
  seconds: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PicasaScanlist {
  found: bool,
  include: Vec<String>,
  exclude: Vec<String>,
}

/// Everything the library view needs in one round-trip: folders (newest first) with photo ids.
/// Read on its own connection, so it never waits for a scan (or makes others wait for it).
#[tauri::command(async)]
pub fn library_snapshot(state: State<'_, AppState>) -> CmdResult<Snapshot> {
  let started = Instant::now();
  let snapshot = db::read(&state, build_snapshot).map_err(err)?;
  if started.elapsed().as_millis() > 400 {
    log::info!("library snapshot: {} pictures in {:?}", snapshot.total_photos, started.elapsed());
  }
  Ok(snapshot)
}

/// One picture's sort keys while a snapshot is built.
struct Entry {
  id: i64,
  date: i64,
  mtime: i64,
  size: i64,
  name: String,
}

fn build_snapshot(conn: &rusqlite::Connection) -> rusqlite::Result<Snapshot> {
  let mut folders: Vec<FolderDto> = {
    let mut stmt = conn.prepare(
      "SELECT id, name, path, description, date_min, date_max, updated, bytes, sort, sort_rev, date_set, place, music, unseen, hidden FROM folders
       WHERE photo_count > 0 ORDER BY updated DESC, name",
    )?;
    let rows = stmt.query_map([], |r| {
      Ok(FolderDto {
        id: r.get(0)?,
        name: r.get(1)?,
        path: r.get(2)?,
        description: r.get(3)?,
        date_min: r.get(4)?,
        date_max: r.get(5)?,
        updated: r.get(6)?,
        bytes: r.get(7)?,
        sort: r.get(8)?,
        reverse: r.get::<_, i64>(9)? != 0,
        date_set: r.get::<_, i64>(10)? != 0,
        place: r.get(11)?,
        music: r.get(12)?,
        photos: Vec::new(),
        stamp: 0,
        unseen: r.get::<_, i64>(13)? != 0,
        hidden: r.get::<_, i64>(14)? != 0,
      })
    })?;
    rows.filter_map(Result::ok).collect()
  };
  let index: HashMap<i64, usize> = folders.iter().enumerate().map(|(i, f)| (f.id, i)).collect();
  let mut entries: Vec<Vec<Entry>> = folders.iter().map(|_| Vec::new()).collect();

  let mut starred = Vec::new();
  let mut geotagged = Vec::new();
  let mut edits = Vec::new();
  let mut videos = Vec::new();
  let mut pdfs = Vec::new();
  let mut office = Vec::new();
  let mut audio = Vec::new();
  let mut hidden = Vec::new();
  let mut recent = Vec::new();
  let mut xmp = Vec::new();
  let recent_since = chrono::Local::now().naive_local().and_utc().timestamp() - 30 * 86_400;
  // Unsorted (one pass over the table); each folder is sorted below. Sorting the whole library
  // in SQL took seconds on a big library.
  let mut stmt = conn.prepare("SELECT id, folder_id, starred, has_gps, edits, name, hidden, mtime, taken, size, xmp, sound_only FROM photos")?;
  let mut rows = stmt.query([])?;
  while let Some(r) = rows.next()? {
    let id: i64 = r.get(0)?;
    let folder_id: i64 = r.get(1)?;
    let name: String = r.get(5)?;
    let mtime: i64 = r.get(7)?;
    if r.get::<_, i64>(2)? != 0 {
      starred.push(id);
    }
    if r.get::<_, i64>(3)? != 0 {
      geotagged.push(id);
    }
    if r.get::<_, i64>(11)? != 0 {
      audio.push((id, crate::audio::sound_only_kind(&name)));
    } else if crate::formats::is_video(&name) {
      videos.push(id);
    } else if crate::formats::is_pdf(&name) {
      pdfs.push(id);
    } else if let Some(k) = crate::office::doc_kind(&name) {
      office.push((id, k as u8));
    } else if let Some(k) = crate::audio::audio_kind(&name) {
      audio.push((id, k));
    }
    if r.get::<_, i64>(6)? != 0 {
      hidden.push(id);
    }
    if mtime >= recent_since {
      recent.push(id);
    }
    if r.get::<_, i64>(10)? != 0 {
      xmp.push(id);
    }
    if let Ok(e) = r.get_ref(4)?.as_str() {
      if !e.is_empty() {
        edits.push((id, e.to_string()));
      }
    }
    if let Some(&i) = index.get(&folder_id) {
      let taken: Option<i64> = r.get(8)?;
      entries[i].push(Entry { id, date: taken.unwrap_or(mtime), mtime, size: r.get(9)?, name });
    }
  }
  drop(rows);
  drop(stmt);

  let mut total = 0i64;
  for (f, mut list) in folders.iter_mut().zip(entries) {
    // The standard order everywhere (src/sorting.ts): dates newest first, sizes biggest first,
    // names A to Z. Ties go by date, then name.
    match f.sort.as_str() {
      "name" => list.sort_by_cached_key(|e| (e.name.to_ascii_lowercase(), e.date, e.name.clone())),
      "size" => list.sort_by(|a, b| b.size.cmp(&a.size).then(b.date.cmp(&a.date)).then_with(|| b.name.cmp(&a.name))),
      "modified" => list.sort_by(|a, b| b.mtime.cmp(&a.mtime).then(b.date.cmp(&a.date)).then_with(|| b.name.cmp(&a.name))),
      _ => list.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.name.cmp(&a.name))),
    }
    for e in &list {
      f.stamp = f.stamp.wrapping_mul(31).wrapping_add((e.id as u32) ^ (e.mtime as u32).rotate_left(13));
    }
    f.photos = list.into_iter().map(|e| e.id).collect();
    total += f.photos.len() as i64;
    if f.reverse {
      f.photos.reverse();
    }
    // A date set in Folder Properties replaces the pictures' dates.
    if f.date_set {
      let set: i64 = conn.query_row("SELECT date_set FROM folders WHERE id = ?1", [f.id], |r| r.get(0)).unwrap_or(0);
      f.date_min = set;
      f.date_max = set;
    }
  }
  let library_id = db::library_id(conn);
  let albums = load_albums(conn)?;
  let (people, faced, unnamed) = crate::people::snapshot(conn)?;
  let projects = load_projects(conn)?;
  Ok(Snapshot { folders, albums, starred, geotagged, edits, total_photos: total, library_id, videos, pdfs, office, audio, hidden, recent, projects, people, faced, unnamed, hidden_password: hidden_password_hash(conn).is_some(), xmp })
}
fn load_albums(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<AlbumDto>> {
  let mut albums: Vec<AlbumDto> = {
    let mut stmt = conn.prepare("SELECT id, name, description, created, sort, sort_rev FROM albums ORDER BY created DESC, id DESC")?;
    let rows = stmt.query_map([], |r| {
      Ok(AlbumDto {
        id: r.get(0)?,
        name: r.get(1)?,
        description: r.get(2)?,
        created: r.get(3)?,
        sort: r.get(4)?,
        reverse: r.get::<_, i64>(5)? != 0,
        photos: Vec::new(),
      })
    })?;
    rows.filter_map(Result::ok).collect()
  };
  let index: HashMap<i64, usize> = albums.iter().enumerate().map(|(i, a)| (a.id, i)).collect();
  // Sort Album By: the album's own order (as arranged) unless a sort was chosen.
  let mut stmt = conn.prepare(
    "SELECT ap.album_id, ap.photo_id FROM album_photos ap JOIN albums a ON a.id = ap.album_id JOIN photos p ON p.id = ap.photo_id
     ORDER BY ap.album_id,
       CASE WHEN a.sort = 'name' THEN p.name END COLLATE NOCASE,
       CASE WHEN a.sort = 'size' THEN p.size END DESC,
       CASE WHEN a.sort = 'modified' THEN p.mtime END DESC,
       CASE WHEN a.sort = 'date' THEN COALESCE(p.taken, p.mtime) END DESC,
       ap.pos",
  )?;
  let mut rows = stmt.query([])?;
  while let Some(r) = rows.next()? {
    if let Some(&i) = index.get(&r.get::<_, i64>(0)?) {
      albums[i].photos.push(r.get(1)?);
    }
  }
  for a in albums.iter_mut().filter(|a| a.reverse) {
    a.photos.reverse();
  }
  Ok(albums)
}

/// Creates an album, optionally seeded with photos; returns its id.
#[tauri::command(async)]
pub fn create_album(state: State<'_, AppState>, name: String, ids: Vec<i64>) -> CmdResult<i64> {
  let mut conn = state.db.lock().map_err(err)?;
  let tx = conn.transaction().map_err(err)?;
  tx.execute("INSERT INTO albums(name) VALUES (?1)", [name.trim()]).map_err(err)?;
  let id = tx.last_insert_rowid();
  append_to_album(&tx, id, &ids).map_err(err)?;
  tx.commit().map_err(err)?;
  Ok(id)
}

#[tauri::command(async)]
pub fn album_add(state: State<'_, AppState>, id: i64, ids: Vec<i64>) -> CmdResult<()> {
  let mut conn = state.db.lock().map_err(err)?;
  let tx = conn.transaction().map_err(err)?;
  append_to_album(&tx, id, &ids).map_err(err)?;
  tx.commit().map_err(err)
}

fn append_to_album(conn: &rusqlite::Connection, album: i64, ids: &[i64]) -> rusqlite::Result<()> {
  let mut pos: i64 = conn.query_row("SELECT COALESCE(MAX(pos), 0) FROM album_photos WHERE album_id = ?1", [album], |r| r.get(0))?;
  let mut stmt = conn.prepare_cached("INSERT OR IGNORE INTO album_photos(album_id, photo_id, pos) VALUES (?1, ?2, ?3)")?;
  for id in ids {
    pos += 1;
    stmt.execute(params![album, id, pos])?;
  }
  Ok(())
}

#[tauri::command(async)]
pub fn album_remove(state: State<'_, AppState>, id: i64, ids: Vec<i64>) -> CmdResult<()> {
  let mut conn = state.db.lock().map_err(err)?;
  let tx = conn.transaction().map_err(err)?;
  for p in ids {
    tx.execute("DELETE FROM album_photos WHERE album_id = ?1 AND photo_id = ?2", params![id, p]).map_err(err)?;
  }
  tx.commit().map_err(err)
}

#[tauri::command(async)]
pub fn update_album(state: State<'_, AppState>, id: i64, name: Option<String>, description: Option<String>) -> CmdResult<()> {
  let conn = state.db.lock().map_err(err)?;
  if let Some(n) = name {
    conn.execute("UPDATE albums SET name = ?1 WHERE id = ?2", params![n.trim(), id]).map_err(err)?;
  }
  if let Some(d) = description {
    conn.execute("UPDATE albums SET description = ?1 WHERE id = ?2", params![d, id]).map_err(err)?;
  }
  Ok(())
}

/// Deletes the album only; the photos stay in their folders.
#[tauri::command(async)]
pub fn delete_album(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
  let conn = state.db.lock().map_err(err)?;
  conn.execute("DELETE FROM albums WHERE id = ?1", [id]).map_err(err)?;
  Ok(())
}

#[tauri::command(async)]
pub fn list_roots(state: State<'_, AppState>) -> CmdResult<Vec<RootDto>> {
  let conn = state.db.lock().map_err(err)?;
  let mut stmt = conn.prepare("SELECT path, excluded FROM roots ORDER BY excluded, path").map_err(err)?;
  let rows = stmt
    .query_map([], |r| {
      let m: i64 = r.get(1)?;
      Ok(RootDto { path: r.get(0)?, excluded: m == 1, mode: match m { 1 => "excluded", 2 => "once", _ => "always" } })
    })
    .map_err(err)?;
  Ok(rows.filter_map(Result::ok).collect())
}

#[tauri::command(async)]
pub fn add_root(app: AppHandle, state: State<'_, AppState>, path: String, excluded: Option<bool>) -> CmdResult<()> {
  {
    let conn = state.db.lock().map_err(err)?;
    conn
      .execute(
        "INSERT INTO roots(path, excluded) VALUES (?1, ?2) ON CONFLICT(path) DO UPDATE SET excluded = excluded.excluded",
        params![path, excluded.unwrap_or(false) as i64],
      )
      .map_err(err)?;
  }
  scanner::spawn_rescan(app);
  Ok(())
}

#[tauri::command(async)]
pub fn remove_root(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<()> {
  {
    let conn = state.db.lock().map_err(err)?;
    conn.execute("DELETE FROM roots WHERE path = ?1", [&path]).map_err(err)?;
  }
  scanner::spawn_rescan(app);
  Ok(())
}

#[tauri::command(async)]
pub fn rescan(app: AppHandle) {
  #[cfg(mobile)]
  crate::sources::refresh(app);
  #[cfg(desktop)]
  scanner::spawn_rescan(app);
}

#[tauri::command(async)]
pub fn scan_status(app: AppHandle) -> ScanProgress {
  ScanProgress { scanning: scanner::is_scanning(&app), ..Default::default() }
}

fn picasa_scanlist_path() -> Option<PathBuf> {
  // Picasa keeps "+path" (scan always) and "path" (excluded) lines in db3/scanlist.txt.
  // Its data dir is configurable (AppLocalDataPath); check the common locations.
  let mut candidates = vec![PathBuf::from(r"C:\Picasa2\Google\Picasa2\db3\scanlist.txt")];
  if let Ok(local) = std::env::var("LOCALAPPDATA") {
    candidates.push(PathBuf::from(local).join(r"Google\Picasa2\db3\scanlist.txt"));
  }
  candidates.into_iter().find(|p| p.exists())
}

#[tauri::command(async)]
pub fn picasa_scanlist() -> PicasaScanlist {
  let Some(path) = picasa_scanlist_path() else {
    return PicasaScanlist { found: false, include: vec![], exclude: vec![] };
  };
  let text = std::fs::read_to_string(path).unwrap_or_default();
  let mut include = Vec::new();
  let mut exclude = Vec::new();
  for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
    match line.strip_prefix('+') {
      Some(p) => include.push(p.to_string()),
      None => exclude.push(line.to_string()),
    }
  }
  PicasaScanlist { found: true, include, exclude }
}

#[tauri::command(async)]
pub fn import_picasa_scanlist(app: AppHandle, state: State<'_, AppState>) -> CmdResult<usize> {
  let list = picasa_scanlist();
  {
    let conn = state.db.lock().map_err(err)?;
    for p in &list.include {
      conn
        .execute("INSERT INTO roots(path, excluded) VALUES (?1, 0) ON CONFLICT(path) DO UPDATE SET excluded = 0", [p])
        .map_err(err)?;
    }
    for p in &list.exclude {
      conn
        .execute("INSERT INTO roots(path, excluded) VALUES (?1, 1) ON CONFLICT(path) DO UPDATE SET excluded = 1", [p])
        .map_err(err)?;
    }
  }
  scanner::spawn_rescan(app);
  Ok(list.include.len())
}

/// Prefix full-text search over file name, folder name/description, caption, tags and camera.
#[tauri::command(async)]
pub fn search(state: State<'_, AppState>, query: String) -> CmdResult<SearchResult> {
  let started = Instant::now();
  let fts = to_fts_query(&query);
  if fts.is_empty() {
    return Ok(SearchResult { ids: vec![], seconds: 0.0 });
  }
  let conn = state.db.lock().map_err(err)?;
  let mut stmt = conn.prepare_cached("SELECT rowid FROM photos_fts WHERE photos_fts MATCH ?1").map_err(err)?;
  let mut ids: Vec<i64> = stmt.query_map([&fts], |r| r.get(0)).map_err(err)?.filter_map(Result::ok).collect();
  // Typing a person's name finds the pictures they're tagged in.
  let tagged = crate::people::search(&conn, &query);
  if !tagged.is_empty() {
    let seen: std::collections::HashSet<i64> = ids.iter().copied().collect();
    ids.extend(tagged.into_iter().filter(|i| !seen.contains(i)));
  }
  Ok(SearchResult { ids, seconds: started.elapsed().as_secs_f64() })
}

/// The search box's words as an FTS5 query. `tag:name` (or `tag:"two words"`, what picking a tag
/// suggestion types) finds only pictures with that tag; other words are prefixes matched anywhere.
fn to_fts_query(q: &str) -> String {
  let mut parts = Vec::new();
  let mut rest = String::new();
  let mut chars = q.chars().peekable();
  let mut at_word = true;
  while let Some(c) = chars.next() {
    if at_word && (c == 't' || c == 'T') {
      let ahead: String = chars.clone().take(3).collect();
      if ahead.eq_ignore_ascii_case("ag:") {
        chars.nth(2);
        let mut tag = String::new();
        if chars.peek() == Some(&'"') {
          chars.next();
          for d in chars.by_ref() {
            if d == '"' {
              break;
            }
            tag.push(d);
          }
        } else {
          while let Some(&d) = chars.peek() {
            if d.is_whitespace() {
              break;
            }
            tag.push(d);
            chars.next();
          }
        }
        let words = words_of(&tag);
        if !words.is_empty() {
          parts.push(format!("tags : \"{}\"", words.join(" ")));
        }
        at_word = false;
        continue;
      }
    }
    at_word = c.is_whitespace();
    rest.push(c);
  }
  parts.extend(plain_query(&rest));
  parts.join(" AND ")
}

fn words_of(s: &str) -> Vec<String> {
  s.split(|c: char| c.is_whitespace() || c == '-' || c == '_' || c == '.')
    .map(|t| t.chars().filter(|c| c.is_alphanumeric()).collect::<String>())
    .filter(|t| !t.is_empty())
    .collect()
}

fn plain_query(q: &str) -> Vec<String> {
  q.split(|c: char| c.is_whitespace() || c == '-' || c == '_' || c == '.')
    .map(|t| t.chars().filter(|c| c.is_alphanumeric()).collect::<String>())
    .filter(|t| !t.is_empty())
    .map(|t| match file_type_alias(&t) {
      // A file type word finds every extension of that type ("heif" finds .HEIC too).
      Some(exts) => format!("(\"{t}\"* OR {})", exts.iter().map(|e| format!("\"{e}\"")).collect::<Vec<_>>().join(" OR ")),
      None => format!("\"{t}\"*"),
    })
    .collect()
}

/// File type words typed in the search box and the extensions they stand for.
fn file_type_alias(word: &str) -> Option<&'static [&'static str]> {
  use crate::formats::{AUDIO, HEIF, PDF, RAW, VIDEO};
  const MP3: &[&str] = &["mp3"];
  const WAV: &[&str] = &["wav", "wave"];
  const DOCS: &[&str] = &["pdf", "docx", "docm", "xlsx", "xlsm", "pptx", "pptm", "ppsx"];
  const WORD: &[&str] = &["docx", "docm"];
  const EXCEL: &[&str] = &["xlsx", "xlsm"];
  const SLIDES: &[&str] = &["pptx", "pptm", "ppsx"];
  const JPEG: &[&str] = &["jpg", "jpeg", "jpe", "jfif"];
  const TIFF: &[&str] = &["tif", "tiff"];
  match word.to_lowercase().as_str() {
    w if HEIF.contains(&w) => Some(HEIF),
    w if JPEG.contains(&w) => Some(JPEG),
    "tif" | "tiff" => Some(TIFF),
    "raw" => Some(RAW),
    "video" | "videos" | "movie" | "movies" => Some(VIDEO),
    "pdf" | "pdfs" => Some(PDF),
    "audio" | "sound" | "sounds" | "music" | "song" | "songs" => Some(AUDIO),
    "mp3" => Some(MP3),
    "wav" | "wave" => Some(WAV),
    "document" | "documents" | "doc" | "docs" | "office" => Some(DOCS),
    "word" | "docx" => Some(WORD),
    "excel" | "xlsx" | "spreadsheet" | "spreadsheets" => Some(EXCEL),
    "powerpoint" | "pptx" | "slides" | "presentation" | "presentations" => Some(SLIDES),
    _ => None,
  }
}

/// A PDF's page sizes in points (width, height), for the page viewer.
#[tauri::command(async)]
pub fn pdf_pages(state: State<'_, AppState>, id: i64) -> CmdResult<Vec<(f32, f32)>> {
  let path: String = db::read(&state, |conn| conn.query_row("SELECT path FROM photos WHERE id = ?1", [id], |r| r.get(0))).map_err(err)?;
  crate::pdf::page_sizes(&path)
}

fn photo_path(state: &State<'_, AppState>, id: i64) -> CmdResult<String> {
  db::read(state, |conn| conn.query_row("SELECT path FROM photos WHERE id = ?1", [id], |r| r.get(0))).map_err(err)
}

/// An Excel workbook's sheets, for the viewer.
#[tauri::command(async)]
pub fn office_sheets(state: State<'_, AppState>, id: i64) -> CmdResult<Vec<crate::office::Sheet>> {
  crate::office::sheets(&photo_path(&state, id)?)
}

/// A PowerPoint file's slides, for the viewer.
#[tauri::command(async)]
pub fn office_slides(state: State<'_, AppState>, id: i64) -> CmdResult<crate::office::Slides> {
  crate::office::slides(&photo_path(&state, id)?)
}

#[tauri::command(async)]
pub fn get_photo(state: State<'_, AppState>, id: i64) -> CmdResult<PhotoDto> {
  db::read(&state, |conn| {
    conn.query_row(
      "SELECT p.id, p.folder_id, f.name, p.path, p.name, p.size, p.mtime, p.taken, p.width, p.height,
              p.exif, p.caption, p.starred, p.edits, p.taken_set IS NOT NULL
       FROM photos p JOIN folders f ON f.id = p.folder_id WHERE p.id = ?1",
      [id],
      |r| {
        let exif: String = r.get(10)?;
        Ok(PhotoDto {
          id: r.get(0)?,
          folder_id: r.get(1)?,
          folder_name: r.get(2)?,
          path: r.get(3)?,
          name: r.get(4)?,
          size: r.get(5)?,
          mtime: r.get(6)?,
          taken: r.get(7)?,
          width: r.get(8)?,
          height: r.get(9)?,
          exif: serde_json::from_str(&exif).unwrap_or_default(),
          caption: r.get(11)?,
          starred: r.get::<_, i64>(12)? != 0,
          edits: r.get(13)?,
          date_adjusted: r.get(14)?,
        })
      },
    )
  })
  .map_err(err)
}

/// The Properties panel's full EXIF list, read from the file (off the database lock). For an
/// online-only file it is what the scan stored.
#[tauri::command(async)]
pub fn photo_properties(state: State<'_, AppState>, id: i64) -> CmdResult<Vec<(String, String)>> {
  let (path, stored): (String, String) =
    db::read(&state, |conn| conn.query_row("SELECT path, exif FROM photos WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))).map_err(err)?;
  Ok(scanner::exif_properties(&path).unwrap_or_else(|| serde_json::from_str(&stored).unwrap_or_default()))
}

#[tauri::command(async)]
pub fn set_star(state: State<'_, AppState>, ids: Vec<i64>, starred: bool) -> CmdResult<()> {
  let paths = set_mark(&state, &ids, "starred", starred)?;
  for p in paths {
    let _ = crate::folderini::save_flag(std::path::Path::new(&p), "star", starred);
  }
  Ok(())
}

/// Sets a yes/no column and returns the pictures' paths (to record it in their folders).
fn set_mark(state: &State<'_, AppState>, ids: &[i64], column: &str, on: bool) -> CmdResult<Vec<String>> {
  let mut conn = state.db.lock().map_err(err)?;
  let tx = conn.transaction().map_err(err)?;
  let mut paths = Vec::with_capacity(ids.len());
  for id in ids {
    tx.execute(&format!("UPDATE photos SET {column} = ?1 WHERE id = ?2"), params![on as i64, id]).map_err(err)?;
    if let Ok(p) = tx.query_row("SELECT path FROM photos WHERE id = ?1", [id], |r| r.get::<_, String>(0)) {
      paths.push(p);
    }
  }
  tx.commit().map_err(err)?;
  Ok(paths)
}

#[tauri::command(async)]
pub fn set_caption(state: State<'_, AppState>, id: i64, caption: String) -> CmdResult<()> {
  let conn = state.db.lock().map_err(err)?;
  conn.execute("UPDATE photos SET caption = ?1 WHERE id = ?2", params![caption, id]).map_err(err)?;
  db::reindex_photo(&conn, id).map_err(err)
}

#[tauri::command(async)]
pub fn set_folder_description(state: State<'_, AppState>, id: i64, description: String) -> CmdResult<()> {
  let mut conn = state.db.lock().map_err(err)?;
  let tx = conn.transaction().map_err(err)?;
  tx.execute("UPDATE folders SET description = ?1 WHERE id = ?2", params![description, id]).map_err(err)?;
  let ids: Vec<i64> = {
    let mut stmt = tx.prepare("SELECT id FROM photos WHERE folder_id = ?1").map_err(err)?;
    let rows = stmt.query_map([id], |r| r.get(0)).map_err(err)?;
    rows.filter_map(Result::ok).collect()
  };
  for pid in ids {
    db::reindex_photo(&tx, pid).map_err(err)?;
  }
  tx.commit().map_err(err)
}

/// Edits are stored as a JSON stack and rendered non-destructively; originals are never touched.
#[tauri::command(async)]
pub fn set_edits(state: State<'_, AppState>, id: i64, edits: String) -> CmdResult<()> {
  let _writing = crate::folderini::EditWrite::begin();
  let path: String = {
    let conn = state.db.lock().map_err(err)?;
    conn.execute("UPDATE photos SET edits = ?1 WHERE id = ?2", params![edits, id]).map_err(err)?;
    conn.query_row("SELECT path FROM photos WHERE id = ?1", [id], |r| r.get(0)).map_err(err)?
  };
  // The folder's .picaluma.ini is the record (as Picasa's .picasa.ini was); the picture itself
  // is only changed by Save.
  if let Err(e) = crate::folderini::save_edits(std::path::Path::new(&path), &edits) {
    log::warn!("edits for {path}: {e}");
  }
  Ok(())
}

/// File › Save (Ctrl+S), as in Picasa: the edited picture replaces the original, which is kept in
/// the folder's `.picalumaoriginals`; the edits are then part of the picture.
#[tauri::command(async)]
pub fn save_picture(app: AppHandle, state: State<'_, AppState>, id: i64, data_base64: String) -> CmdResult<()> {
  let bytes = base64::engine::general_purpose::STANDARD.decode(data_base64.as_bytes()).map_err(err)?;
  let (path, edits): (String, String) = {
    let conn = state.db.lock().map_err(err)?;
    conn.query_row("SELECT path, edits FROM photos WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(err)?
  };
  crate::folderini::save_over(std::path::Path::new(&path), &bytes, &edits)?;
  let (size, mtime) = file_stamp(&path);
  {
    let conn = state.db.lock().map_err(err)?;
    // The new file date straight away: thumbnails are cached by it, and the grid asks for the new
    // one before the rescan gets here. Dimensions are re-read; orientation is now upright.
    conn
      .execute("UPDATE photos SET edits = '', meta_done = 0, faces_done = 0, dhash = NULL, orientation = 1, size = ?2, mtime = ?3 WHERE id = ?1", params![id, size, mtime])
      .map_err(err)?;
  }
  scanner::spawn_rescan(app);
  Ok(())
}

/// File › Undo Save: the original comes back from `.picalumaoriginals` (or Picasa's
/// `.picasaoriginals`), with the edits it had.
#[tauri::command(async)]
pub fn undo_save_picture(app: AppHandle, state: State<'_, AppState>, id: i64) -> CmdResult<String> {
  let path: String = {
    let conn = state.db.lock().map_err(err)?;
    conn.query_row("SELECT path FROM photos WHERE id = ?1", [id], |r| r.get(0)).map_err(err)?
  };
  let edits = crate::folderini::undo_save(std::path::Path::new(&path))?;
  let (size, mtime) = file_stamp(&path);
  {
    let conn = state.db.lock().map_err(err)?;
    conn
      .execute(
        "UPDATE photos SET edits = ?1, meta_done = 0, faces_done = 0, dhash = NULL, size = ?3, mtime = ?4 WHERE id = ?2",
        params![if edits == "[]" { "" } else { edits.as_str() }, id, size, mtime],
      )
      .map_err(err)?;
  }
  scanner::spawn_rescan(app);
  Ok(edits)
}

/// A picture file's size and date as the scanner records them.
fn file_stamp(path: &str) -> (i64, i64) {
  match std::fs::metadata(path) {
    Ok(m) => (m.len() as i64, m.modified().map(scanner::local_naive_secs).unwrap_or(0)),
    Err(_) => (0, 0),
  }
}

/// Whether these pictures have a saved original (for File › Undo Save).
#[tauri::command(async)]
pub fn saved_originals(state: State<'_, AppState>, ids: Vec<i64>) -> CmdResult<Vec<i64>> {
  let paths: Vec<(i64, String)> = {
    let conn = state.db.lock().map_err(err)?;
    let mut stmt = conn.prepare_cached("SELECT path FROM photos WHERE id = ?1").map_err(err)?;
    ids.iter().filter_map(|id| stmt.query_row([id], |r| r.get::<_, String>(0)).ok().map(|p| (*id, p))).collect()
  };
  Ok(paths.into_iter().filter(|(_, p)| crate::folderini::original_of(std::path::Path::new(p)).is_some()).map(|(id, _)| id).collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagCount {
  tag: String,
  count: i64,
}

/// Tags are stored comma-separated in `photos.tags` and indexed by FTS, so search finds them.
#[tauri::command(async)]
pub fn set_tags(state: State<'_, AppState>, ids: Vec<i64>, add: Vec<String>, remove: Vec<String>) -> CmdResult<()> {
  let mut conn = state.db.lock().map_err(err)?;
  let tx = conn.transaction().map_err(err)?;
  for id in ids {
    let current: String = tx.query_row("SELECT tags FROM photos WHERE id = ?1", [id], |r| r.get(0)).map_err(err)?;
    let mut tags: Vec<String> = current.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
    tags.retain(|t| !remove.iter().any(|r| r.eq_ignore_ascii_case(t)));
    for a in &add {
      let a = a.trim();
      if !a.is_empty() && !tags.iter().any(|t| t.eq_ignore_ascii_case(a)) {
        tags.push(a.to_string());
      }
    }
    tx.execute("UPDATE photos SET tags = ?1 WHERE id = ?2", params![tags.join(", "), id]).map_err(err)?;
    db::reindex_photo(&tx, id).map_err(err)?;
  }
  tx.commit().map_err(err)
}

#[tauri::command(async)]
pub fn get_tags(state: State<'_, AppState>, ids: Vec<i64>) -> CmdResult<Vec<TagCount>> {
  let conn = state.db.lock().map_err(err)?;
  let mut counts: HashMap<String, i64> = HashMap::new();
  for id in ids {
    let tags: String = conn.query_row("SELECT tags FROM photos WHERE id = ?1", [id], |r| r.get(0)).unwrap_or_default();
    for t in tags.split(',').map(str::trim).filter(|t| !t.is_empty()) {
      *counts.entry(t.to_string()).or_default() += 1;
    }
  }
  let mut out: Vec<TagCount> = counts.into_iter().map(|(tag, count)| TagCount { tag, count }).collect();
  out.sort_by(|a, b| a.tag.to_lowercase().cmp(&b.tag.to_lowercase()));
  Ok(out)
}

/// Search-box suggestions: tags and folder names starting with the typed prefix, with counts.
#[tauri::command(async)]
pub fn suggest(state: State<'_, AppState>, prefix: String) -> CmdResult<Vec<TagCount>> {
  let p = prefix.trim().to_lowercase();
  if p.is_empty() {
    return Ok(vec![]);
  }
  let conn = state.db.lock().map_err(err)?;
  let mut counts: HashMap<String, i64> = HashMap::new();
  let mut stmt = conn.prepare_cached("SELECT tags FROM photos WHERE tags != ''").map_err(err)?;
  let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(err)?;
  for tags in rows.filter_map(Result::ok) {
    for t in tags.split(',').map(str::trim).filter(|t| t.to_lowercase().starts_with(&p)) {
      *counts.entry(t.to_string()).or_default() += 1;
    }
  }
  let mut out: Vec<TagCount> = counts.into_iter().map(|(tag, count)| TagCount { tag, count }).collect();
  out.sort_by(|a, b| b.count.cmp(&a.count).then(a.tag.cmp(&b.tag)));
  out.truncate(8);
  Ok(out)
}

/// "Open File": hand the photo to the system's default viewer/editor.
#[tauri::command(async)]
pub fn open_in_default_app(app: AppHandle, path: String) -> CmdResult<()> {
  use tauri_plugin_opener::OpenerExt;
  app.opener().open_path(path, None::<&str>).map_err(err)
}

/// Folder › Remove from Picaluma: exclude the folder from future scans and drop it now.
#[tauri::command(async)]
pub fn exclude_folder(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<()> {
  {
    let conn = state.db.lock().map_err(err)?;
    conn
      .execute("INSERT INTO roots(path, excluded) VALUES (?1, 1) ON CONFLICT(path) DO UPDATE SET excluded = 1", [&path])
      .map_err(err)?;
    conn
      .execute("DELETE FROM photos_fts WHERE rowid IN (SELECT p.id FROM photos p JOIN folders f ON f.id = p.folder_id WHERE f.path = ?1)", [&path])
      .map_err(err)?;
    conn.execute("DELETE FROM folders WHERE path = ?1", [&path]).map_err(err)?;
  }
  scanner::spawn_rescan(app);
  Ok(())
}

/// Lets the UI write diagnostics into the app log (visible in `tauri dev` output).
#[tauri::command(async)]
pub fn ui_log(message: String) {
  log::info!("[ui] {message}");
}

/// Writes a rendered (edited) copy produced by the frontend canvas and returns the path used.
#[tauri::command(async)]
pub fn export_picture(path: String, data_base64: String, source: Option<String>, strip_gps: Option<bool>) -> CmdResult<String> {
  let mut bytes = base64::engine::general_purpose::STANDARD.decode(data_base64.as_bytes()).map_err(err)?;
  // Keep the camera details of the picture it was made from (Options › Privacy can drop the place).
  if let Some(old) = source.and_then(|s| std::fs::read(s).ok()) {
    bytes = crate::exifcopy::transplant(&old, &bytes, strip_gps.unwrap_or(false));
  }
  // Never overwrite: "beach.jpg" becomes "beach (2).jpg" if the name is taken.
  let path = PathBuf::from(path);
  let dir = path.parent().map(PathBuf::from).unwrap_or_default();
  std::fs::create_dir_all(&dir).map_err(err)?;
  let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
  let target = crate::fileops::unique_target(&dir, name);
  std::fs::write(&target, bytes).map_err(err)?;
  Ok(target.to_string_lossy().into_owned())
}

/// Saves a file made in the window (Create › Movie): the bytes come raw (no base64 for a large
/// video) and the target path in the `path` header. Never overwrites; returns the path used.
#[tauri::command(async)]
pub fn write_bytes(request: tauri::ipc::Request<'_>) -> CmdResult<String> {
  let tauri::ipc::InvokeBody::Raw(data) = request.body() else { return Err("expected file data".into()) };
  let path = request.headers().get("path").and_then(|v| v.to_str().ok()).ok_or("no path")?;
  let path = PathBuf::from(percent_decode(path).ok_or("bad path")?);
  let dir = path.parent().map(PathBuf::from).unwrap_or_default();
  std::fs::create_dir_all(&dir).map_err(err)?;
  let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
  let target = crate::fileops::unique_target(&dir, name);
  std::fs::write(&target, data).map_err(err)?;
  Ok(target.to_string_lossy().into_owned())
}

fn percent_decode(s: &str) -> Option<String> {
  let b = s.as_bytes();
  let mut out = Vec::with_capacity(b.len());
  let mut i = 0;
  while i < b.len() {
    if b[i] == b'%' && i + 2 < b.len() {
      out.push(u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).ok()?, 16).ok()?);
      i += 3;
    } else {
      out.push(b[i]);
      i += 1;
    }
  }
  String::from_utf8(out).ok()
}

/// A sound file the user picked (Create › Movie music) may be played through
/// `photo://localhost/media?p=…`; nothing else outside the library can be.
#[tauri::command(async)]
pub fn allow_media(path: String) -> CmdResult<()> {
  if !std::path::Path::new(&path).is_file() {
    return Err(format!("{path} isn't a file."));
  }
  crate::thumbs::allow_media(path);
  Ok(())
}

/// The user opened a folder: list and index it now, ahead of the running scan.
#[tauri::command(async)]
pub fn prioritize_folder(app: AppHandle, id: i64) {
  if id <= 0 {
    return; // albums aren't folders on disk
  }
  crate::people::prioritize(id);
  std::thread::spawn(move || scanner::scan_folder_now(&app, id));
}

/// Folder › Hide Folder / Unhide Folder (Picasa keeps hidden folders under Hidden Folders).
#[tauri::command(async)]
pub fn hide_folders(state: State<'_, AppState>, ids: Vec<i64>, hide: bool) -> CmdResult<()> {
  let mut conn = state.db.lock().map_err(err)?;
  let tx = conn.transaction().map_err(err)?;
  for id in ids {
    tx.execute("UPDATE folders SET hidden = ?2 WHERE id = ?1", rusqlite::params![id, hide as i64]).map_err(err)?;
  }
  tx.commit().map_err(err)
}

fn hidden_password_hash(conn: &rusqlite::Connection) -> Option<String> {
  conn.query_row("SELECT value FROM meta WHERE key = 'hidden_password'", [], |r| r.get::<_, String>(0)).ok().filter(|v| !v.is_empty())
}

/// "salt:hex(sha256(salt + password))".
fn hash_password(salt: &str, password: &str) -> String {
  use sha2::{Digest, Sha256};
  let digest = Sha256::digest(format!("{salt}{password}").as_bytes());
  let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
  format!("{salt}:{hex}")
}

fn password_matches(stored: &str, password: &str) -> bool {
  stored.split_once(':').is_some_and(|(salt, _)| hash_password(salt, password) == stored)
}

/// Hidden Folders › the password asked before hidden folders are shown. True when it's right
/// (or when there is no password).
#[tauri::command(async)]
pub fn check_hidden_password(state: State<'_, AppState>, password: String) -> CmdResult<bool> {
  let conn = state.db.lock().map_err(err)?;
  Ok(hidden_password_hash(&conn).is_none_or(|h| password_matches(&h, &password)))
}

/// Hidden Folders › Add / Change / Remove Password. `old` must match the current password;
/// an empty `new` removes it.
#[tauri::command(async)]
pub fn set_hidden_password(state: State<'_, AppState>, old: String, new: String) -> CmdResult<()> {
  let conn = state.db.lock().map_err(err)?;
  if let Some(h) = hidden_password_hash(&conn) {
    if !password_matches(&h, &old) {
      return Err("That password isn't right.".into());
    }
  }
  let value = if new.is_empty() {
    String::new()
  } else {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    hash_password(&format!("{nanos:x}"), &new)
  };
  conn.execute("INSERT OR REPLACE INTO meta(key, value) VALUES ('hidden_password', ?1)", [value]).map_err(err)?;
  Ok(())
}

/// The user opened a folder: it's no longer bold.
#[tauri::command(async)]
pub fn folder_seen(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
  let conn = state.db.lock().map_err(err)?;
  conn.execute("UPDATE folders SET unseen = 0 WHERE id = ?1 AND unseen = 1", [id]).map_err(err)?;
  Ok(())
}

/// Folder › Sort Folder By / Album › Sort Album By. `id` < 0 is an album (as in the UI).
#[tauri::command(async)]
pub fn set_sort(state: State<'_, AppState>, id: i64, sort: String, reverse: Option<bool>) -> CmdResult<()> {
  let allowed = ["", "date", "modified", "name", "size"];
  if !allowed.contains(&sort.as_str()) {
    return Err(format!("unknown sort {sort}"));
  }
  let rev = reverse.unwrap_or(false) as i64;
  let conn = state.db.lock().map_err(err)?;
  if id < 0 {
    conn.execute("UPDATE albums SET sort = ?1, sort_rev = ?3 WHERE id = ?2", params![sort, -id, rev]).map_err(err)?;
  } else {
    let sort = if sort == "date" { "" } else { sort.as_str() };
    conn.execute("UPDATE folders SET sort = ?1, sort_rev = ?3 WHERE id = ?2", params![sort, id, rev]).map_err(err)?;
  }
  Ok(())
}

/// Folder Properties (double-click a folder): the date (0 = automatic, from its pictures), the
/// place taken and slideshow music. Name and description have their own commands.
#[tauri::command(async)]
pub fn set_folder_props(state: State<'_, AppState>, id: i64, date: i64, place: String, music: String) -> CmdResult<()> {
  if !music.is_empty() && !std::path::Path::new(&music).is_file() {
    return Err(format!("{music} isn't a file."));
  }
  let conn = state.db.lock().map_err(err)?;
  conn
    .execute("UPDATE folders SET date_set = ?2, place = ?3, music = ?4 WHERE id = ?1", params![id, date.max(0), place.trim(), music])
    .map_err(err)?;
  Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DateFilter {
  ids: Vec<i64>,
  /// True when `ids` lists the photos to hide (older ones) because that list is shorter.
  exclude: bool,
}

/// Toolbar › Filters date slider: photos taken (or, without EXIF, modified) since `since`.
/// Whichever list is shorter is returned, so a large library never sends 700k ids.
#[tauri::command(async)]
pub fn photos_since(state: State<'_, AppState>, since: i64) -> CmdResult<DateFilter> {
  let conn = state.db.lock().map_err(err)?;
  let total: i64 = conn.query_row("SELECT COUNT(*) FROM photos", [], |r| r.get(0)).map_err(err)?;
  let newer: i64 = conn
    .query_row("SELECT COUNT(*) FROM photos WHERE COALESCE(taken, mtime) >= ?1", [since], |r| r.get(0))
    .map_err(err)?;
  let exclude = newer * 2 > total;
  let sql = if exclude {
    "SELECT id FROM photos WHERE COALESCE(taken, mtime) < ?1"
  } else {
    "SELECT id FROM photos WHERE COALESCE(taken, mtime) >= ?1"
  };
  let mut stmt = conn.prepare(sql).map_err(err)?;
  let ids = stmt.query_map([since], |r| r.get(0)).map_err(err)?.filter_map(Result::ok).collect();
  Ok(DateFilter { ids, exclude })
}

/// Picture › Hide / Unhide.
#[tauri::command(async)]
pub fn set_hidden(state: State<'_, AppState>, ids: Vec<i64>, hidden: bool) -> CmdResult<()> {
  let paths = set_mark(&state, &ids, "hidden", hidden)?;
  for p in paths {
    let _ = crate::folderini::save_flag(std::path::Path::new(&p), "hidden", hidden);
  }
  Ok(())
}

/// Places: [id, latitude, longitude] of geotagged pictures — the given ones, or all.
#[tauri::command(async)]
pub fn places(state: State<'_, AppState>, ids: Option<Vec<i64>>) -> CmdResult<Vec<(i64, f64, f64)>> {
  let conn = state.db.lock().map_err(err)?;
  let mut out = Vec::new();
  match ids {
    Some(ids) => {
      let mut stmt = conn.prepare_cached("SELECT lat, lon FROM photos WHERE id = ?1 AND lat IS NOT NULL").map_err(err)?;
      for id in ids {
        if let Ok((lat, lon)) = stmt.query_row([id], |r| Ok((r.get(0)?, r.get(1)?))) {
          out.push((id, lat, lon));
        }
      }
    }
    None => {
      let mut stmt = conn.prepare("SELECT id, lat, lon FROM photos WHERE lat IS NOT NULL AND hidden = 0").map_err(err)?;
      let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
      out.extend(rows.filter_map(Result::ok));
    }
  }
  Ok(out)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirEntry {
  name: String,
  path: String,
  has_children: bool,
}

/// Folder Manager tree: the drives (no `path`), or the folders inside `path`.
#[tauri::command(async)]
pub fn list_dirs(app: AppHandle, path: Option<String>) -> Vec<DirEntry> {
  let has_children = |p: &std::path::Path| {
    std::fs::read_dir(p)
      .map(|rd| rd.filter_map(Result::ok).take(400).any(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false) && !hidden_name(&e.file_name().to_string_lossy())))
      .unwrap_or(false)
  };
  let Some(path) = path else {
    let mut out = Vec::new();
    #[cfg(windows)]
    for letter in b'A'..=b'Z' {
      let root = format!("{}:\\", letter as char);
      if std::path::Path::new(&root).exists() {
        out.push(DirEntry { name: format!("{}:", letter as char), path: root.clone(), has_children: true });
      }
    }
    #[cfg(not(windows))]
    {
      use tauri::Manager;
      // Picasa for Mac's names: Pictures, Documents, the home folder, the disks, "On My Mac".
      if let Ok(p) = app.path().picture_dir() {
        out.push(DirEntry { name: "Pictures".into(), path: p.to_string_lossy().into_owned(), has_children: true });
      }
      if let Ok(p) = app.path().document_dir() {
        out.push(DirEntry { name: "Documents".into(), path: p.to_string_lossy().into_owned(), has_children: true });
      }
      if let Ok(home) = app.path().home_dir() {
        out.push(DirEntry { name: home.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or("Home".into()), path: home.to_string_lossy().into_owned(), has_children: true });
      }
      let vols = if cfg!(target_os = "macos") { "/Volumes" } else { "/media" };
      if let Ok(rd) = std::fs::read_dir(vols) {
        for e in rd.filter_map(Result::ok) {
          out.push(DirEntry { name: e.file_name().to_string_lossy().into_owned(), path: e.path().to_string_lossy().into_owned(), has_children: true });
        }
      }
      out.push(DirEntry { name: if cfg!(target_os = "macos") { "On My Mac".into() } else { "/".into() }, path: "/".into(), has_children: true });
    }
    let _ = &app;
    return out;
  };
  let mut out: Vec<DirEntry> = std::fs::read_dir(&path)
    .map(|rd| {
      rd.filter_map(Result::ok)
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| !hidden_name(&e.file_name().to_string_lossy()))
        .map(|e| {
          let p = e.path();
          DirEntry { name: e.file_name().to_string_lossy().into_owned(), has_children: has_children(&p), path: p.to_string_lossy().into_owned() }
        })
        .collect()
    })
    .unwrap_or_default();
  out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
  out
}

/// System and hidden folders the tree doesn't show.
fn hidden_name(n: &str) -> bool {
  n.starts_with('.') || n.starts_with('$') || matches!(n, "System Volume Information" | "Recovery" | "PerfLogs" | "Windows" | "node_modules")
}

/// Folder Manager › OK: each folder's new setting — "always" (Scan Always), "once" (Scan Once),
/// "remove" (Remove from Picaluma) or "none" (no setting of its own) — then rescan.
#[tauri::command(async)]
pub fn apply_folder_manager(app: AppHandle, state: State<'_, AppState>, changes: Vec<(String, String)>) -> CmdResult<()> {
  {
    let mut conn = state.db.lock().map_err(err)?;
    let tx = conn.transaction().map_err(err)?;
    for (path, mode) in &changes {
      match mode.as_str() {
        "none" => {
          tx.execute("DELETE FROM roots WHERE path = ?1", [path]).map_err(err)?;
        }
        m => {
          let v = match m {
            "always" => 0,
            "remove" => 1,
            "once" => 2,
            _ => return Err(format!("unknown setting {m}")),
          };
          tx.execute("INSERT INTO roots(path, excluded) VALUES (?1, ?2) ON CONFLICT(path) DO UPDATE SET excluded = ?2", params![path, v]).map_err(err)?;
        }
      }
    }
    tx.commit().map_err(err)?;
  }
  scanner::spawn_rescan(app);
  Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDto {
  id: i64,
  /// "collage" or "movie".
  kind: String,
  name: String,
  created: i64,
  /// The file it made ("" if none was kept).
  output: String,
  /// Pictures it was made from (those still in the library).
  photos: Vec<i64>,
  /// The options used, to make it again.
  settings: String,
}

fn load_projects(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<ProjectDto>> {
  let mut stmt = conn.prepare("SELECT id, kind, name, created, output, photos, settings FROM projects ORDER BY created DESC, id DESC")?;
  let rows = stmt.query_map([], |r| {
    let photos: String = r.get(5)?;
    Ok(ProjectDto {
      id: r.get(0)?,
      kind: r.get(1)?,
      name: r.get(2)?,
      created: r.get(3)?,
      output: r.get(4)?,
      photos: serde_json::from_str(&photos).unwrap_or_default(),
      settings: r.get(6)?,
    })
  })?;
  let mut out: Vec<ProjectDto> = rows.filter_map(Result::ok).collect();
  // Drop pictures that have since left the library.
  let mut exists = conn.prepare_cached("SELECT 1 FROM photos WHERE id = ?1")?;
  for p in out.iter_mut() {
    p.photos.retain(|id| exists.exists([id]).unwrap_or(false));
  }
  Ok(out)
}

/// Remembers a collage or movie in Projects.
#[tauri::command(async)]
pub fn add_project(state: State<'_, AppState>, kind: String, name: String, output: String, photos: Vec<i64>, settings: String) -> CmdResult<i64> {
  let conn = state.db.lock().map_err(err)?;
  conn
    .execute(
      "INSERT INTO projects(kind, name, output, photos, settings, created) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
      params![kind, name, output, serde_json::to_string(&photos).map_err(err)?, settings, chrono::Local::now().naive_local().and_utc().timestamp()],
    )
    .map_err(err)?;
  Ok(conn.last_insert_rowid())
}

/// Projects › Rename / Delete (deleting forgets the project; the file it made stays).
#[tauri::command(async)]
pub fn update_project(state: State<'_, AppState>, id: i64, name: Option<String>, delete: Option<bool>) -> CmdResult<()> {
  let conn = state.db.lock().map_err(err)?;
  if delete.unwrap_or(false) {
    conn.execute("DELETE FROM projects WHERE id = ?1", [id]).map_err(err)?;
  } else if let Some(n) = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) {
    conn.execute("UPDATE projects SET name = ?1 WHERE id = ?2", params![n, id]).map_err(err)?;
  }
  Ok(())
}


/// View › Thumbnail Caption: the text under each visible thumbnail — "filename", "caption",
/// "tags" or "resolution".
#[tauri::command(async)]
pub fn photo_labels(state: State<'_, AppState>, ids: Vec<i64>, kind: String) -> CmdResult<Vec<(i64, String)>> {
  let col = match kind.as_str() {
    "filename" => "name",
    "caption" => "caption",
    "tags" => "tags",
    "resolution" => "CASE WHEN width > 0 THEN width || ' x ' || height ELSE '' END",
    _ => return Err(format!("unknown caption {kind}")),
  };
  let conn = state.db.lock().map_err(err)?;
  let mut stmt = conn.prepare_cached(&format!("SELECT {col} FROM photos WHERE id = ?1")).map_err(err)?;
  let mut out = Vec::with_capacity(ids.len());
  for id in ids.into_iter().take(2000) {
    if let Ok(text) = stmt.query_row([id], |r| r.get::<_, String>(0)) {
      out.push((id, text.trim().to_string()));
    }
  }
  Ok(out)
}

#[cfg(test)]
mod search_tests {
  use super::to_fts_query;

  #[test]
  fn file_type_words_find_every_extension_of_the_type() {
    let c = rusqlite::Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE VIRTUAL TABLE f USING fts5(name); INSERT INTO f(name) VALUES ('IMG_1.HEIC'), ('b.heif'), ('c.jpg'), ('d.JPEG'), ('e.CR2'), ('heifer.png');").unwrap();
    let n = |q: &str| -> i64 { c.query_row("SELECT COUNT(*) FROM f WHERE f MATCH ?1", [to_fts_query(q)], |r| r.get(0)).unwrap() };
    assert_eq!(n("heif"), 3); // .HEIC, .heif and the "heifer" prefix
    assert_eq!(n("heic"), 2);
    assert_eq!(n("jpeg"), 2);
    assert_eq!(n("raw"), 1);
    assert_eq!(n("img heif"), 1);
  }

  #[test]
  fn tag_words_find_only_tagged_pictures() {
    let c = rusqlite::Connection::open_in_memory().unwrap();
    c.execute_batch(
      "CREATE VIRTUAL TABLE photos_fts USING fts5(name, tags);
       INSERT INTO photos_fts(name, tags) VALUES ('4d2u_menu.jpg', ''), ('a.jpg', '4D2U'), ('b.jpg', 'Hong Kong, 4D2U'), ('c.jpg', 'Kong Hong');",
    )
    .unwrap();
    let n = |q: &str| -> i64 { c.query_row("SELECT COUNT(*) FROM photos_fts WHERE photos_fts MATCH ?1", [to_fts_query(q)], |r| r.get(0)).unwrap() };
    assert_eq!(n("4d2u"), 3); // file name and tags
    assert_eq!(n("tag:4D2U"), 2); // tags only
    assert_eq!(n("tag:\"Hong Kong\""), 1);
    assert_eq!(n("tag:4D2U b"), 1);
    assert_eq!(n("menu tag:4d2u"), 0);
  }
}

#[cfg(test)]
mod hidden_password_tests {
  use super::{hash_password, password_matches};

  /// Hidden Folders: only the same password opens it; the salt makes equal passwords differ.
  #[test]
  fn password_checks() {
    let stored = hash_password("ab12", "s3cret");
    assert!(password_matches(&stored, "s3cret"));
    assert!(!password_matches(&stored, "S3cret"));
    assert!(!password_matches(&stored, ""));
    assert_ne!(stored, hash_password("cd34", "s3cret"));
    assert!(!password_matches("garbage", "s3cret"));
  }
}
