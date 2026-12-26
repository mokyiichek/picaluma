//! Pictures that aren't files on a disk: the phone's photo library and online drives.
//!
//! They are ordinary rows in the library, so the grid, folders, search, stars and albums work on
//! them unchanged. Only their bytes come from somewhere else, and the start of `path` says where:
//! `phone:/<id>/photo.jpg` or `dropbox:/trips/img.jpg`. The originals are never changed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};

use crate::db;

pub const PHONE: &str = "phone:";
pub const DROPBOX: &str = "dropbox:";

/// Rows written per transaction, so the first pictures show at once and the library is never
/// locked for long.
const BATCH: usize = 500;
/// Each batch is this many times bigger than the one before.
const GROWTH: usize = 4;

#[cfg(mobile)]
pub fn is_remote(path: &str) -> bool {
  path.starts_with(PHONE) || path.starts_with(DROPBOX)
}

/// One picture or movie as its source lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
  pub path: String,
  pub name: String,
  /// The folder it's shown in: its path (unique) and name.
  pub folder: String,
  pub folder_name: String,
  pub size: i64,
  /// Naive-local seconds, as everywhere in the library.
  pub mtime: i64,
  pub taken: Option<i64>,
  pub width: i64,
  pub height: i64,
  pub place: Option<(f64, f64)>,
  /// Starred when first seen (a Favourite on the phone); afterwards the star is Picaluma's own.
  pub starred: bool,
}

/// Naive-local seconds for a UTC timestamp.
pub fn local_secs(utc: i64) -> i64 {
  use chrono::TimeZone;
  chrono::Local.timestamp_opt(utc, 0).single().map(|d| d.naive_local().and_utc().timestamp()).unwrap_or(utc)
}

/// Adds and updates pictures. Returns how many changed.
pub fn put(conn: &mut Connection, items: &[Item], online: bool) -> rusqlite::Result<usize> {
  let tx = conn.transaction()?;
  let mut folders: HashMap<String, i64> = HashMap::new();
  let mut touched = std::collections::HashSet::new();
  let mut changed = 0;
  for it in items {
    let folder = match folders.get(&it.folder) {
      Some(id) => *id,
      None => {
        tx.execute(
          "INSERT INTO folders(path, name) VALUES (?1, ?2) ON CONFLICT(path) DO UPDATE SET name = excluded.name",
          params![it.folder, it.folder_name],
        )?;
        let id: i64 = tx.query_row("SELECT id FROM folders WHERE path = ?1", [&it.folder], |r| r.get(0))?;
        folders.insert(it.folder.clone(), id);
        id
      }
    };
    let old: Option<(i64, i64, i64, i64, String)> = tx
      .prepare_cached("SELECT id, folder_id, mtime, size, name FROM photos WHERE path = ?1")?
      .query_row([&it.path], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
      .ok();
    let mut searchable = true;
    if let Some((_, f, mtime, size, name)) = &old {
      searchable = *f != folder || *name != it.name;
      if *f == folder && *mtime == it.mtime && *size == it.size && *name == it.name {
        continue;
      }
      touched.insert(*f);
    }
    // Complete as listed: nothing here may be opened in the background (EXIF, XMP, faces), because
    // that would download it.
    let id: i64 = tx
      .prepare_cached(
        "INSERT INTO photos(folder_id, path, name, size, mtime, taken, width, height, has_gps, lat, lon, starred, cloud, meta_done, xmp_done, faces_done)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 1, 1, 2)
         ON CONFLICT(path) DO UPDATE SET folder_id = excluded.folder_id, name = excluded.name, size = excluded.size,
           mtime = excluded.mtime, taken = COALESCE(taken_set, excluded.taken), width = excluded.width, height = excluded.height,
           has_gps = excluded.has_gps, lat = excluded.lat, lon = excluded.lon
         RETURNING id",
      )?
      .query_row(
        params![
          folder,
          it.path,
          it.name,
          it.size,
          it.mtime,
          it.taken,
          it.width,
          it.height,
          it.place.is_some() as i64,
          it.place.map(|p| p.0),
          it.place.map(|p| p.1),
          it.starred as i64,
          online as i64
        ],
        |r| r.get(0),
      )?;
    if searchable {
      db::reindex_photo(&tx, id)?;
    }
    touched.insert(folder);
    changed += 1;
  }
  for f in touched {
    db::refresh_folder(&tx, f)?;
  }
  tx.commit()?;
  Ok(changed)
}

/// Takes out a picture, or everything below a folder.
pub fn remove(conn: &mut Connection, paths: &[String]) -> rusqlite::Result<usize> {
  let tx = conn.transaction()?;
  let mut gone = 0;
  let mut touched = std::collections::HashSet::new();
  for path in paths {
    let below = format!("{}/", path.trim_end_matches('/'));
    // A range on the path's index; LIKE would read every row and trip over % and _ in names.
    let above = format!("{}0", path.trim_end_matches('/')); // '0' follows '/'
    let rows: Vec<(i64, i64)> = tx
      .prepare_cached("SELECT id, folder_id FROM photos WHERE path = ?1 OR (path >= ?2 AND path < ?3)")?
      .query_map(params![path, below, above], |r| Ok((r.get(0)?, r.get(1)?)))?
      .filter_map(Result::ok)
      .collect();
    for (id, folder) in rows {
      tx.execute("DELETE FROM photos_fts WHERE rowid = ?1", [id])?;
      tx.execute("DELETE FROM photos WHERE id = ?1", [id])?;
      touched.insert(folder);
      gone += 1;
    }
  }
  for f in touched {
    db::refresh_folder(&tx, f)?;
  }
  tx.commit()?;
  Ok(gone)
}

/// A second connection to the same library for one long write.
fn writer(main: &Connection) -> rusqlite::Result<Connection> {
  // A star given meanwhile waits for the batch instead of failing.
  main.busy_timeout(std::time::Duration::from_secs(60))?;
  let conn = Connection::open(main.path().unwrap_or_default())?;
  conn.busy_timeout(std::time::Duration::from_secs(60))?;
  conn.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY; PRAGMA foreign_keys=ON; PRAGMA cache_size=-131072;")?;
  Ok(conn)
}

/// How many pictures a source has in the library.
pub fn count(conn: &Connection, prefix: &str) -> rusqlite::Result<usize> {
  conn.query_row("SELECT COUNT(*) FROM photos WHERE path >= ?1 AND path < ?2", params![format!("{prefix}/"), format!("{prefix}0")], |r| r.get::<_, i64>(0)).map(|n| n as usize)
}

/// Takes out the pictures of a source that aren't among `live`.
pub fn keep_only(db: &Arc<Mutex<Connection>>, prefix: &str, live: &std::collections::HashSet<String>) -> rusqlite::Result<usize> {
  let mut conn = db.lock().unwrap();
  let gone: Vec<String> = {
    let mut stmt = conn.prepare("SELECT path FROM photos WHERE path >= ?1 AND path < ?2")?;
    let rows = stmt.query_map(params![format!("{prefix}/"), format!("{prefix}0")], |r| r.get::<_, String>(0))?;
    rows.filter_map(Result::ok).filter(|p| !live.contains(p)).collect()
  };
  if gone.is_empty() { Ok(0) } else { remove(&mut conn, &gone) }
}

/// Makes the library match a source's complete listing. `each` runs after every batch written.
pub fn replace_all(db: &Arc<Mutex<Connection>>, prefix: &str, items: &[Item], online: bool, mut each: impl FnMut(usize)) -> rusqlite::Result<(usize, usize)> {
  let known: Vec<String> = {
    let conn = db.lock().unwrap();
    let mut stmt = conn.prepare("SELECT path FROM photos WHERE path >= ?1 AND path < ?2")?;
    let rows = stmt.query_map(params![format!("{prefix}/"), format!("{prefix}0")], |r| r.get(0))?;
    rows.filter_map(Result::ok).collect()
  };
  // The ids in the paths are random, so every batch rewrites much of the path index. Growing
  // batches keep that to a few times: a phone with 560,000 pictures wrote over a gigabyte with
  // batches of 500. The big ones use a connection of their own, so the library stays readable.
  let mut own: Option<Connection> = None;
  let mut changed = 0;
  let mut done = 0;
  let mut size = BATCH;
  while done < items.len() {
    let batch = &items[done..(done + size).min(items.len())];
    if size > BATCH && own.is_none() {
      own = Some(writer(&db.lock().unwrap())?);
    }
    changed += match &mut own {
      Some(conn) => put(conn, batch, online)?,
      None => put(&mut db.lock().unwrap(), batch, online)?,
    };
    done += batch.len();
    each(done);
    size *= GROWTH;
  }
  if let Some(conn) = own.filter(|_| changed > BATCH) {
    let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
  }
  let live: std::collections::HashSet<&str> = items.iter().map(|i| i.path.as_str()).collect();
  let gone: Vec<String> = known.into_iter().filter(|p| !live.contains(p.as_str())).collect();
  let removed = if gone.is_empty() { 0 } else { remove(&mut db.lock().unwrap(), &gone)? };
  Ok((changed, removed))
}

#[cfg(test)]
mod tests {
  use super::*;

  fn library(name: &str) -> (std::path::PathBuf, Arc<Mutex<Connection>>) {
    let dir = std::env::temp_dir().join(format!("picaluma-remote-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let conn = db::open(&dir.join("library.db")).unwrap();
    (dir, Arc::new(Mutex::new(conn)))
  }

  fn item(path: &str, folder: &str, mtime: i64) -> Item {
    Item { path: path.into(), name: path.rsplit('/').next().unwrap().into(), folder: folder.into(), folder_name: folder.rsplit('/').next().unwrap().into(), mtime, size: 1, ..Default::default() }
  }

  fn count(db: &Arc<Mutex<Connection>>, sql: &str) -> i64 {
    db.lock().unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
  }

  #[test]
  fn a_listing_adds_updates_and_removes() {
    let (dir, db) = library("listing");
    let a = item("dropbox:/trip/a.jpg", "dropbox:/trip", 10);
    let b = item("dropbox:/trip/b.jpg", "dropbox:/trip", 20);
    let first = [a.clone(), b.clone()];
    assert_eq!(replace_all(&db, DROPBOX, &first, true, |_| {}).unwrap(), (2, 0));
    assert_eq!(replace_all(&db, DROPBOX, &first, true, |_| {}).unwrap(), (0, 0), "nothing changed, nothing written");
    assert_eq!(count(&db, "SELECT photo_count FROM folders"), 2);

    // A star survives an update, and a missing picture leaves its folder and the search.
    db.lock().unwrap().execute("UPDATE photos SET starred = 1 WHERE name = 'a.jpg'", []).unwrap();
    let newer = Item { mtime: 11, ..a };
    assert_eq!(replace_all(&db, DROPBOX, &[newer], true, |_| {}).unwrap(), (1, 1));
    assert_eq!(count(&db, "SELECT starred FROM photos WHERE mtime = 11"), 1);
    assert_eq!(count(&db, "SELECT photo_count FROM folders"), 1);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM photos_fts WHERE photos_fts MATCH 'b*'"), 0);
    let _ = std::fs::remove_dir_all(dir);
  }

  #[test]
  fn sources_do_not_touch_each_other() {
    let (dir, db) = library("sources");
    replace_all(&db, PHONE, &[item("phone:/1/photo.jpg", "phone:/2026/2026-12", 1)], false, |_| {}).unwrap();
    replace_all(&db, DROPBOX, &[item("dropbox:/x.jpg", "dropbox:/", 1)], true, |_| {}).unwrap();
    replace_all(&db, DROPBOX, &[], true, |_| {}).unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM photos"), 1);
    assert_eq!(count(&db, "SELECT cloud FROM photos"), 0);
    let _ = std::fs::remove_dir_all(dir);
  }

  #[test]
  fn removing_a_folder_leaves_its_neighbours() {
    let (dir, db) = library("folder");
    let items = ["dropbox:/a/1.jpg", "dropbox:/a/sub/2.jpg", "dropbox:/a b/3.jpg", "dropbox:/ab/4.jpg"];
    let items: Vec<Item> = items.iter().map(|p| item(p, p.rsplit_once('/').unwrap().0, 1)).collect();
    put(&mut db.lock().unwrap(), &items, true).unwrap();
    assert_eq!(remove(&mut db.lock().unwrap(), &["dropbox:/a".into()]).unwrap(), 2);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM photos"), 2);
    let _ = std::fs::remove_dir_all(dir);
  }

  /// How much a first import of a big phone library writes to storage:
  /// `cargo test --release --lib -- --ignored --nocapture first_import`
  #[test]
  #[ignore]
  #[cfg(target_os = "macos")]
  fn first_import_writes() {
    extern "C" {
      fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
    }
    // rusage_info_v2: a 16-byte uuid, then 64-bit counters; the 19th is ri_diskio_byteswritten.
    let written = || {
      let mut b = [0u64; 64];
      unsafe { proc_pid_rusage(std::process::id() as i32, 2, b.as_mut_ptr()) };
      b[2 + 17]
    };
    let n: u64 = std::env::var("N").ok().and_then(|v| v.parse().ok()).unwrap_or(60_000);
    let items: Vec<Item> = (0..n)
      .map(|i| {
        // Asset ids are random, so neighbours in time are far apart in the path index.
        let r = (i + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let (y, m) = (2026 - i / 6000, 12 - (i / 500) % 12);
        Item {
          name: format!("{y}-{m:02}-{:02} {:02}.{:02}.{:02}.jpg", 1 + i % 28, r % 24, r % 60, (r >> 8) % 60),
          mtime: 1_790_000_000 - i as i64 * 900,
          ..item(&format!("phone:/{r:016X}-{:016X}_L0_001/photo.jpg", r.rotate_left(29)), &format!("phone:/{y}/{y}-{m:02}"), 0)
        }
      })
      .collect();
    let (dir, db) = library("import");
    let (from, t) = (written(), std::time::Instant::now());
    let mut last = t;
    let mut longest = std::time::Duration::ZERO;
    replace_all(&db, PHONE, &items, false, |_| {
      longest = longest.max(last.elapsed());
      last = std::time::Instant::now();
    })
    .unwrap();
    let size = std::fs::metadata(dir.join("library.db")).unwrap().len();
    println!("{n} pictures: {} MB written, library {} MB, {:?}, longest batch {longest:?}", (written() - from) / 1_000_000, size / 1_000_000, t.elapsed());
    let _ = std::fs::remove_dir_all(dir);
  }
}
