use std::path::{Path, PathBuf};

use rusqlite::Connection;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS roots (
  id       INTEGER PRIMARY KEY,
  path     TEXT NOT NULL UNIQUE,
  excluded INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS folders (
  id          INTEGER PRIMARY KEY,
  path        TEXT NOT NULL UNIQUE,
  name        TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  date_min    INTEGER NOT NULL DEFAULT 0,
  date_max    INTEGER NOT NULL DEFAULT 0,
  updated     INTEGER NOT NULL DEFAULT 0,
  photo_count INTEGER NOT NULL DEFAULT 0,
  bytes       INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS photos (
  id          INTEGER PRIMARY KEY,
  folder_id   INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  path        TEXT NOT NULL UNIQUE,
  name        TEXT NOT NULL,
  size        INTEGER NOT NULL,
  mtime       INTEGER NOT NULL,
  taken       INTEGER,
  width       INTEGER NOT NULL DEFAULT 0,
  height      INTEGER NOT NULL DEFAULT 0,
  orientation INTEGER NOT NULL DEFAULT 1,
  make        TEXT NOT NULL DEFAULT '',
  model       TEXT NOT NULL DEFAULT '',
  has_gps     INTEGER NOT NULL DEFAULT 0,
  exif        TEXT NOT NULL DEFAULT '[]',
  caption     TEXT NOT NULL DEFAULT '',
  tags        TEXT NOT NULL DEFAULT '',
  starred     INTEGER NOT NULL DEFAULT 0,
  edits       TEXT NOT NULL DEFAULT '',
  meta_done   INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS photos_by_folder ON photos(folder_id, taken, name);

CREATE VIRTUAL TABLE IF NOT EXISTS photos_fts USING fts5(
  name, folder, caption, tags, camera,
  tokenize = 'unicode61 remove_diacritics 2',
  prefix = '1 2 3'
);
"#;

/// Open the library, repairing it if it is damaged: a broken database is moved aside, a fresh
/// one is created, and whatever is still readable (watched folders, folders, photo rows with
/// stars/captions/tags/edits) is copied across. The next scan fills in anything missing, so the
/// app always starts.
pub fn open(path: &Path) -> rusqlite::Result<Connection> {
  match open_checked(path) {
    Ok(conn) => Ok(conn),
    Err(e) => {
      log::error!("library database is damaged ({e}); rebuilding it");
      let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
      let damaged = path.with_file_name(format!("library.damaged-{stamp}.db"));
      for suffix in ["", "-wal", "-shm"] {
        let from = PathBuf::from(format!("{}{suffix}", path.display()));
        let to = PathBuf::from(format!("{}{suffix}", damaged.display()));
        if from.exists() {
          let _ = std::fs::rename(&from, &to);
        }
      }
      let conn = open_checked(path)?;
      salvage(&conn, &damaged);
      Ok(conn)
    }
  }
}

/// A read-only connection for lookups that must not wait for the scanner (thumbnails): with WAL,
/// readers carry on while a scan writes.
pub fn open_reader(path: &Path) -> rusqlite::Result<Connection> {
  let conn = Connection::open_with_flags(
    path,
    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX | rusqlite::OpenFlags::SQLITE_OPEN_URI,
  )?;
  conn.busy_timeout(std::time::Duration::from_secs(2))?;
  Ok(conn)
}

/// Runs a read on this thread's read-only connection, so the library view and the Properties
/// panel never queue behind a scan or a slow write holding the main connection. Falls back to
/// the main connection when the reader can't be opened.
pub fn read<T>(state: &crate::AppState, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> rusqlite::Result<T> {
  thread_local! {
    static READER: std::cell::RefCell<Option<Connection>> = const { std::cell::RefCell::new(None) };
  }
  let mut f = Some(f);
  let done = READER.with(|cell| {
    let mut reader = cell.borrow_mut();
    if reader.is_none() {
      *reader = open_reader(&state.data_dir.join("library.db")).ok();
      if let Some(conn) = reader.as_ref() {
        let _ = conn.execute_batch("PRAGMA cache_size=-32768; PRAGMA temp_store=MEMORY;");
      }
    }
    reader.as_ref().map(|conn| (f.take().unwrap())(conn))
  });
  match done {
    Some(result) => result,
    None => {
      let conn = state.db.lock().map_err(|_| rusqlite::Error::InvalidQuery)?;
      (f.take().unwrap())(&conn)
    }
  }
}

fn open_checked(path: &Path) -> rusqlite::Result<Connection> {
  let conn = Connection::open(path)?;
  conn.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
  conn.execute_batch(
    "PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY; PRAGMA foreign_keys=ON; PRAGMA cache_size=-65536;",
  )?;
  let status: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
  if status != "ok" {
    return Err(rusqlite::Error::SqliteFailure(
      rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
      Some(status.lines().next().unwrap_or("corrupt").to_string()),
    ));
  }
  conn.execute_batch(SCHEMA)?;
  migrate(&conn)?;
  Ok(conn)
}

/// Best-effort copy of readable data from a damaged library. Each step may fail independently.
fn salvage(conn: &Connection, damaged: &Path) {
  if conn.execute("ATTACH DATABASE ?1 AS old", [damaged.to_string_lossy()]).is_err() {
    return;
  }
  let steps = [
    ("roots", "INSERT OR IGNORE INTO roots(path, excluded) SELECT path, excluded FROM old.roots"),
    ("folders", "INSERT OR IGNORE INTO folders(id, path, name, description) SELECT id, path, name, description FROM old.folders"),
    (
      "photos",
      "INSERT OR IGNORE INTO photos(id, folder_id, path, name, size, mtime, taken, width, height, orientation, make, model,
         has_gps, exif, caption, tags, starred, edits)
       SELECT id, folder_id, path, name, size, mtime, taken, width, height, orientation, make, model,
         has_gps, exif, caption, tags, starred, edits FROM old.photos",
    ),
  ];
  let album_steps = [
    ("albums", "INSERT OR IGNORE INTO albums(id, name, description, created) SELECT id, name, description, created FROM old.albums"),
    (
      "album photos",
      "INSERT OR IGNORE INTO album_photos(album_id, photo_id, pos)
       SELECT a.album_id, a.photo_id, a.pos FROM old.album_photos a WHERE a.photo_id IN (SELECT id FROM photos)",
    ),
  ];
  for (name, sql) in steps.into_iter().chain(album_steps) {
    match conn.execute(sql, []) {
      Ok(n) => log::info!("salvaged {n} {name}"),
      Err(e) => log::warn!("could not salvage {name}: {e}"),
    }
  }
  let _ = conn.execute_batch(
    "DELETE FROM photos_fts;
     INSERT INTO photos_fts(rowid, name, folder, caption, tags, camera)
       SELECT p.id, p.name, f.name || ' ' || f.description, p.caption, p.tags, p.make || ' ' || p.model
       FROM photos p JOIN folders f ON f.id = p.folder_id;",
  );
  let _ = conn.execute("DETACH DATABASE old", []);
}

const SOUND_ONLY_STEP: &str = "ALTER TABLE photos ADD COLUMN sound_only INTEGER NOT NULL DEFAULT 0;
   UPDATE photos SET meta_done = 0 WHERE width = 0 AND cloud = 0
     AND (name LIKE '%.mp4' OR name LIKE '%.m4v' OR name LIKE '%.mov' OR name LIKE '%.qt' OR name LIKE '%.3gp' OR name LIKE '%.3g2');
   UPDATE photos SET width = 0, height = 0 WHERE name LIKE '%.mp3' OR name LIKE '%.wav' OR name LIKE '%.wave';";

/// Additive migrations for libraries created by older versions.
fn migrate(conn: &Connection) -> rusqlite::Result<()> {
  let has = |col: &str| -> rusqlite::Result<bool> {
    let mut stmt = conn.prepare("SELECT 1 FROM pragma_table_info('photos') WHERE name = ?1")?;
    stmt.exists([col])
  };
  // v0.3: two-phase scanning. Rows from older versions were fully read at scan time.
  if !has("meta_done")? {
    conn.execute_batch("ALTER TABLE photos ADD COLUMN meta_done INTEGER NOT NULL DEFAULT 1")?;
  }
  conn.execute_batch("CREATE INDEX IF NOT EXISTS photos_pending ON photos(meta_done) WHERE meta_done = 0")?;
  // v0.7.33: finds a folder whose name changed only in capitals (Windows and macOS disks ignore case).
  conn.execute_batch("CREATE INDEX IF NOT EXISTS folders_path_nocase ON folders(path COLLATE NOCASE)")?;
  // v0.7.7: Folder › Sort Folder By / Sort Album By ('' = date taken, 'modified', 'name', 'size').
  let has_col = |table: &str, col: &str| -> rusqlite::Result<bool> {
    let mut stmt = conn.prepare(&format!("SELECT 1 FROM pragma_table_info('{table}') WHERE name = ?1"))?;
    stmt.exists([col])
  };
  if !has_col("folders", "sort")? {
    conn.execute_batch("ALTER TABLE folders ADD COLUMN sort TEXT NOT NULL DEFAULT ''")?;
  }
  // v0.7.34: folders with pictures you haven't looked at yet are shown in bold, as in Picasa.
  // Folders already in the library count as seen.
  if !has_col("folders", "unseen")? {
    conn.execute_batch("ALTER TABLE folders ADD COLUMN unseen INTEGER NOT NULL DEFAULT 0")?;
  }
  // v0.7.63: Folder › Hide Folder (shown under Hidden Folders, optionally behind a password).
  if !has_col("folders", "hidden")? {
    conn.execute_batch("ALTER TABLE folders ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0")?;
  }
  // v0.7.1: online-only cloud files (OneDrive / Synology / Dropbox placeholders, Google Drive
  // streaming). They're listed but never read in the background, so scanning doesn't download them.
  if !has("cloud")? {
    conn.execute_batch("ALTER TABLE photos ADD COLUMN cloud INTEGER NOT NULL DEFAULT 0")?;
  }
  // v0.5: albums. Photos are referenced by id; deleting a photo drops it from its albums.
  conn.execute_batch(
    "CREATE TABLE IF NOT EXISTS albums (
       id          INTEGER PRIMARY KEY,
       name        TEXT NOT NULL,
       description TEXT NOT NULL DEFAULT '',
       created     INTEGER NOT NULL DEFAULT (strftime('%s','now'))
     );
     CREATE TABLE IF NOT EXISTS album_photos (
       album_id INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
       photo_id INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
       pos      INTEGER NOT NULL,
       PRIMARY KEY (album_id, photo_id)
     );",
  )?;
  // A per-library id, used in image URLs so the webview's HTTP cache never mixes up libraries.
  conn.execute_batch("CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)")?;
  let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
  conn.execute("INSERT OR IGNORE INTO meta(key, value) VALUES ('library_id', ?1)", [format!("{nanos:x}")])?;
  if !has_col("albums", "sort")? {
    conn.execute_batch("ALTER TABLE albums ADD COLUMN sort TEXT NOT NULL DEFAULT ''")?;
  }
  // v0.7.9: People. Faces are found in the background (faces_done: 0 to do, 1 done, 2 skipped).
  // Face state: 0 unnamed, 1 named, 2 suggested name awaiting confirmation, 3 ignored.
  // Face source: 0 found by Picaluma, 1 added by hand, 2 imported from Picasa's name tags.
  // v0.7.15: Projects (Picasa's section for the collages and movies you made).
  conn.execute_batch(
    "CREATE TABLE IF NOT EXISTS projects (
       id       INTEGER PRIMARY KEY,
       kind     TEXT NOT NULL,
       name     TEXT NOT NULL,
       created  INTEGER NOT NULL DEFAULT (strftime('%s','now')),
       output   TEXT NOT NULL DEFAULT '',
       photos   TEXT NOT NULL DEFAULT '[]',
       settings TEXT NOT NULL DEFAULT '{}'
     );",
  )?;
  // v0.7.13: Sort Folder By › Reverse order, and Folder Properties (Picasa's double-click on a
  // folder): a date set by hand (0 = automatic), place taken and slideshow music.
  if !has_col("folders", "sort_rev")? {
    conn.execute_batch(
      "ALTER TABLE folders ADD COLUMN sort_rev INTEGER NOT NULL DEFAULT 0;
       ALTER TABLE folders ADD COLUMN date_set INTEGER NOT NULL DEFAULT 0;
       ALTER TABLE folders ADD COLUMN place TEXT NOT NULL DEFAULT '';
       ALTER TABLE folders ADD COLUMN music TEXT NOT NULL DEFAULT '';
       ALTER TABLE albums ADD COLUMN sort_rev INTEGER NOT NULL DEFAULT 0;",
    )?;
  }
  // v0.7.20: Tools › Find Similar Pictures (a 64-bit picture fingerprint).
  if !has("dhash")? {
    conn.execute_batch("ALTER TABLE photos ADD COLUMN dhash INTEGER")?;
  }
  // v0.7.19: Picture › Adjust Date and Time (the date set by hand wins over the camera's).
  if !has("taken_set")? {
    conn.execute_batch("ALTER TABLE photos ADD COLUMN taken_set INTEGER")?;
  }
  // v0.7.11: Places (EXIF GPS positions, in degrees).
  if !has("lat")? {
    conn.execute_batch("ALTER TABLE photos ADD COLUMN lat REAL; ALTER TABLE photos ADD COLUMN lon REAL;")?;
  }
  // v0.7.10: Picture › Hide.
  if !has("hidden")? {
    conn.execute_batch("ALTER TABLE photos ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0")?;
  }
  // v0.7.66: XMP (inside pictures and in sidecar files), read once for every picture.
  if !has("xmp_done")? {
    conn.execute_batch("ALTER TABLE photos ADD COLUMN xmp INTEGER NOT NULL DEFAULT 0; ALTER TABLE photos ADD COLUMN xmp_done INTEGER NOT NULL DEFAULT 0;")?;
  }
  conn.execute_batch("CREATE INDEX IF NOT EXISTS photos_xmp_pending ON photos(folder_id) WHERE xmp_done = 0;")?;
  // v0.7.68: MP4 / MOV files with sound but no picture are shown as sound files. Movies whose frame
  // size wasn't found are read once more to tell. (0.7.67 stored the icon's size for MP3 and WAV.)
  if !has("sound_only")? {
    conn.execute_batch(SOUND_ONLY_STEP)?;
  }
  if !has("faces_done")? {
    conn.execute_batch("ALTER TABLE photos ADD COLUMN faces_done INTEGER NOT NULL DEFAULT 0")?;
  }
  conn.execute_batch(
    "CREATE INDEX IF NOT EXISTS photos_faces_pending ON photos(faces_done) WHERE faces_done = 0;
     CREATE INDEX IF NOT EXISTS photos_faces_todo ON photos(COALESCE(taken, mtime) DESC) WHERE faces_done = 0;
     CREATE TABLE IF NOT EXISTS people (
       id      INTEGER PRIMARY KEY,
       name    TEXT NOT NULL UNIQUE COLLATE NOCASE,
       cover   INTEGER,
       created INTEGER NOT NULL DEFAULT (strftime('%s','now'))
     );
     CREATE TABLE IF NOT EXISTS faces (
       id        INTEGER PRIMARY KEY,
       photo_id  INTEGER NOT NULL REFERENCES photos(id) ON DELETE CASCADE,
       x REAL NOT NULL, y REAL NOT NULL, w REAL NOT NULL, h REAL NOT NULL,
       score     REAL NOT NULL DEFAULT 0,
       emb       BLOB,
       person_id INTEGER REFERENCES people(id) ON DELETE SET NULL,
       state     INTEGER NOT NULL DEFAULT 0,
       cluster   INTEGER,
       source    INTEGER NOT NULL DEFAULT 0
     );
     CREATE INDEX IF NOT EXISTS faces_photo ON faces(photo_id);
     CREATE INDEX IF NOT EXISTS faces_person ON faces(person_id, state);
     CREATE INDEX IF NOT EXISTS faces_cluster ON faces(cluster) WHERE state = 0;
     CREATE TABLE IF NOT EXISTS face_rejects (
       face_id   INTEGER NOT NULL REFERENCES faces(id) ON DELETE CASCADE,
       person_id INTEGER NOT NULL REFERENCES people(id) ON DELETE CASCADE,
       PRIMARY KEY (face_id, person_id)
     );",
  )?;
  // v0.7.62: a face taken out of an unnamed group (✖) stays on its own when faces are regrouped.
  let faces_has_solo: bool = conn.prepare("SELECT 1 FROM pragma_table_info('faces') WHERE name = 'solo'")?.exists([])?;
  if !faces_has_solo {
    conn.execute_batch("ALTER TABLE faces ADD COLUMN solo INTEGER NOT NULL DEFAULT 0")?;
  }
  // v0.7.64: Office lock files ("~$Budget.xls") and macOS "._" copies were listed as documents
  // and pictures. They're skipped now; the ones already listed leave once.
  let cleaned: bool = conn.prepare("SELECT 1 FROM meta WHERE key = 'temp_files_dropped'")?.exists([])?;
  if !cleaned {
    const TEMP: &str = "(name LIKE '~$%' OR name LIKE '.%')";
    let folders: Vec<i64> = {
      let mut stmt = conn.prepare(&format!("SELECT DISTINCT folder_id FROM photos WHERE {TEMP}"))?;
      let rows = stmt.query_map([], |r| r.get(0))?;
      rows.filter_map(Result::ok).collect()
    };
    if !folders.is_empty() {
      conn.execute_batch(&format!("DELETE FROM photos_fts WHERE rowid IN (SELECT id FROM photos WHERE {TEMP}); DELETE FROM photos WHERE {TEMP};"))?;
      for f in folders {
        refresh_folder(conn, f)?;
      }
    }
    conn.execute("INSERT OR REPLACE INTO meta(key, value) VALUES ('temp_files_dropped', '1')", [])?;
  }
  newest_first(conn)?;
  // Edit › Undo of a delete keeps the deleted rows here until the app quits. Dropped at every
  // start: undo doesn't outlive the session, and the copies always match today's columns.
  conn.execute_batch(
    "DROP TABLE IF EXISTS undo_photos; DROP TABLE IF EXISTS undo_album_photos;
     DROP TABLE IF EXISTS undo_faces; DROP TABLE IF EXISTS undo_face_rejects; DROP TABLE IF EXISTS undo_trash;",
  )?;
  Ok(())
}

pub fn library_id(conn: &Connection) -> String {
  conn.query_row("SELECT value FROM meta WHERE key = 'library_id'", [], |r| r.get(0)).unwrap_or_default()
}

/// Keeps the library file small. Every re-index leaves the old full-text rows in the index's
/// segments until they are merged (11k photos had grown a 530 MB index), so merge them, and
/// rewrite the file when more than a quarter of it is free pages. Runs after each scan.
pub fn compact(conn: &Connection) -> rusqlite::Result<()> {
  let started = std::time::Instant::now();
  conn.execute("INSERT INTO photos_fts(photos_fts) VALUES('optimize')", [])?;
  let free: i64 = conn.query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
  let pages: i64 = conn.query_row("PRAGMA page_count", [], |r| r.get(0))?;
  let vacuum = pages > 2_560 && free * 4 > pages;
  if vacuum {
    conn.execute_batch("VACUUM")?;
  }
  conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
  log::info!("library compacted in {:?} (vacuum: {vacuum}, {free} of {pages} pages were free)", started.elapsed());
  Ok(())
}

/// v0.7.71: pictures sorted by date are newest first, like everything else sorted by date. Before,
/// they were oldest first and "Reverse order" gave newest first; those folders keep what they show.
fn newest_first(conn: &Connection) -> rusqlite::Result<()> {
  if conn.prepare("SELECT 1 FROM meta WHERE key = 'newest_first'")?.exists([])? {
    return Ok(());
  }
  conn.execute_batch(
    "UPDATE folders SET sort_rev = 0 WHERE sort = '' AND sort_rev = 1;
     UPDATE albums SET sort_rev = 0 WHERE sort = 'date' AND sort_rev = 1;
     INSERT INTO meta(key, value) VALUES ('newest_first', '1');",
  )
}

/// Rebuild one photo's full-text row. Called after insert/update and caption edits.
pub fn reindex_photo(conn: &Connection, photo_id: i64) -> rusqlite::Result<()> {
  conn.execute("DELETE FROM photos_fts WHERE rowid = ?1", [photo_id])?;
  conn.execute(
    "INSERT INTO photos_fts(rowid, name, folder, caption, tags, camera)
     SELECT p.id, p.name, f.name || ' ' || f.description, p.caption, p.tags, p.make || ' ' || p.model
     FROM photos p JOIN folders f ON f.id = p.folder_id WHERE p.id = ?1",
    [photo_id],
  )?;
  Ok(())
}

/// Recompute a folder's cached aggregates after its photos change.
pub fn refresh_folder(conn: &Connection, folder_id: i64) -> rusqlite::Result<()> {
  conn.execute(
    "UPDATE folders SET
       photo_count = (SELECT COUNT(*) FROM photos WHERE folder_id = ?1),
       bytes       = (SELECT COALESCE(SUM(size), 0) FROM photos WHERE folder_id = ?1),
       date_min    = (SELECT COALESCE(MIN(COALESCE(taken, mtime)), 0) FROM photos WHERE folder_id = ?1),
       date_max    = (SELECT COALESCE(MAX(COALESCE(taken, mtime)), 0) FROM photos WHERE folder_id = ?1),
       updated     = (SELECT COALESCE(MAX(mtime), 0) FROM photos WHERE folder_id = ?1)
     WHERE id = ?1",
    [folder_id],
  )?;
  Ok(())
}

#[cfg(test)]
mod sound_only_tests {
  use super::*;

  #[test]
  fn upgrading_reads_movies_without_a_size_once_more() {
    let conn = Connection::open_in_memory().unwrap();
    conn
      .execute_batch(
        "CREATE TABLE photos(id INTEGER PRIMARY KEY, name TEXT, width INTEGER, height INTEGER, cloud INTEGER, meta_done INTEGER);
         INSERT INTO photos(name, width, height, cloud, meta_done) VALUES
           ('voice.MP4', 0, 0, 0, 1), ('movie.mp4', 576, 1024, 0, 1), ('online.mp4', 0, 0, 1, 1), ('broken.jpg', 0, 0, 0, 1), ('song.mp3', 480, 360, 0, 1);",
      )
      .unwrap();
    conn.execute_batch(SOUND_ONLY_STEP).unwrap();
    let again: Vec<String> = conn.prepare("SELECT name FROM photos WHERE meta_done = 0").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(again, ["voice.MP4"]);
    assert_eq!(conn.query_row("SELECT width FROM photos WHERE name = 'song.mp3'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
  }
}

#[cfg(test)]
mod compact_tests {
  use super::*;
  use rusqlite::params;

  #[test]
  fn compact_shrinks_a_churned_index() {
    let dir = std::env::temp_dir().join(format!("picaluma-compact-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let conn = open(&dir.join("library.db")).unwrap();
    conn.execute("INSERT INTO folders(path, name) VALUES ('/p', 'Trip')", []).unwrap();
    for i in 0..300 {
      conn
        .execute("INSERT INTO photos(folder_id, path, name, size, mtime) VALUES (1, ?1, ?2, 1, 1)", params![format!("/p/IMG_{i}.jpg"), format!("IMG_{i}.jpg")])
        .unwrap();
    }
    // Re-index every photo many times, one transaction each, as scanning does.
    for _ in 0..20 {
      for id in 1..=300 {
        reindex_photo(&conn, id).unwrap();
      }
    }
    let size = |c: &Connection| -> i64 { c.query_row("SELECT SUM(LENGTH(block)) FROM photos_fts_data", [], |r| r.get(0)).unwrap() };
    let before = size(&conn);
    compact(&conn).unwrap();
    let after = size(&conn);
    assert!(after < before, "index {before} -> {after} bytes");
    let hits: i64 = conn.query_row("SELECT COUNT(*) FROM photos_fts WHERE photos_fts MATCH 'img*'", [], |r| r.get(0)).unwrap();
    assert_eq!(hits, 300, "search still finds every photo");
    let _ = std::fs::remove_dir_all(&dir);
  }
}

#[cfg(test)]
mod newest_first_tests {
  use super::*;

  #[test]
  fn reversed_dates_keep_their_look_once() {
    let conn = Connection::open_in_memory().unwrap();
    conn
      .execute_batch(
        "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT);
         CREATE TABLE folders(id INTEGER PRIMARY KEY, sort TEXT, sort_rev INTEGER);
         CREATE TABLE albums(id INTEGER PRIMARY KEY, sort TEXT, sort_rev INTEGER);
         INSERT INTO folders VALUES (1, '', 1), (2, '', 0), (3, 'name', 1);
         INSERT INTO albums VALUES (1, 'date', 1), (2, '', 1);",
      )
      .unwrap();
    let revs = |sql: &str| -> Vec<i64> { conn.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect() };
    newest_first(&conn).unwrap();
    assert_eq!(revs("SELECT sort_rev FROM folders ORDER BY id"), [0, 0, 1]);
    assert_eq!(revs("SELECT sort_rev FROM albums ORDER BY id"), [0, 1]);
    // Reversed afterwards means oldest first, and stays.
    conn.execute("UPDATE folders SET sort_rev = 1 WHERE id = 2", []).unwrap();
    newest_first(&conn).unwrap();
    assert_eq!(revs("SELECT sort_rev FROM folders ORDER BY id"), [0, 1, 1]);
  }
}
