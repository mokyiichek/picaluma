//! Live watching of the watched folders, like Picasa's "Scan Always": the operating system
//! reports changes (ReadDirectoryChangesW, FSEvents, inotify), and only the folders that changed
//! are listed again, a moment after a burst of changes settles (a download or a sync writes a
//! file in pieces), or after `MAX_WAIT` when the changes never stop. This doesn't wait for a
//! running scan: a first scan of a big library takes hours.
//!
//! Reports can get lost: Windows drops them without a word when many files change at once, and
//! network drives stop reporting after a disconnect. So every folder's modification time is
//! remembered (adding, removing or renaming anything in a folder changes it), and a light check
//! compares them when the user comes back to the window, and every few minutes. That reads no
//! folder contents: 100,000 folders take about a third of a second on a local disk.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use notify::{EventKind, RecursiveMode, Watcher};
use rayon::prelude::*;
use rusqlite::Connection;
use tauri::{AppHandle, Emitter, Manager};

use crate::scanner::{self, ScanProgress};
use crate::AppState;

/// Quiet time after the last change before listing again.
const SETTLE: Duration = Duration::from_millis(1500);
/// Changes that keep coming (a long sync) are handled at least this often.
const MAX_WAIT: Duration = Duration::from_secs(8);
/// Time between light checks while Picaluma is the active window, and while it isn't.
const CHECK_ACTIVE: Duration = Duration::from_secs(5 * 60);
const CHECK_BACKGROUND: Duration = Duration::from_secs(15 * 60);
/// Shortest time between checks when the user comes back to the window, or reports got lost.
const CHECK_GAP: Duration = Duration::from_secs(15);

/// Every folder seen in the watched folders, with its modification time when it was last read.
pub type Known = Mutex<HashMap<PathBuf, i64>>;

#[derive(Default)]
struct Pending {
  paths: HashSet<PathBuf>,
  first: Option<Instant>,
  last: Option<Instant>,
  /// Don't wait for things to settle (found by a check, so they already have).
  now: bool,
  /// A full scan is listing the folders, so not every folder is known yet.
  listing: bool,
  /// Folders to look at again when that listing is done.
  later: HashSet<PathBuf>,
}

impl Pending {
  fn add(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
    self.paths.extend(paths);
    let now = Instant::now();
    self.first.get_or_insert(now);
    self.last = Some(now);
  }

  fn take(&mut self) -> HashSet<PathBuf> {
    let settled = self.last.is_some_and(|t| t.elapsed() >= SETTLE) || self.first.is_some_and(|t| t.elapsed() >= MAX_WAIT);
    if !settled && !self.now {
      return HashSet::new();
    }
    (self.first, self.last, self.now) = (None, None, false);
    std::mem::take(&mut self.paths)
  }
}

#[derive(Default)]
pub struct Watch {
  watcher: Mutex<Option<notify::RecommendedWatcher>>,
  roots: Mutex<Vec<String>>,
  /// Watched folders the system wouldn't watch (a drive that isn't connected).
  failed: Mutex<Vec<String>>,
  pending: Arc<Mutex<Pending>>,
  known: Known,
  /// Folders with new or changed pictures, waiting to be indexed.
  to_index: Mutex<BTreeSet<PathBuf>>,
  active: AtomicBool,
  checking: AtomicBool,
  check_wanted: Arc<AtomicBool>,
  /// When the last check ended, and how long it took.
  last_check: Mutex<Option<(Instant, Duration)>>,
}

/// Starts the background threads: one lists changed folders, one indexes their pictures (so a
/// large folder copied in doesn't hold up the next change).
pub fn start(app: &AppHandle) {
  let lister = app.clone();
  std::thread::spawn(move || loop {
    std::thread::sleep(Duration::from_millis(500));
    let watch = lister.state::<Watch>();
    let ready = watch.pending.lock().unwrap().take();
    if !ready.is_empty() {
      process(&lister, ready);
    }
    if check_due(&watch) {
      spawn_check(&lister);
    }
  });
  let indexer = app.clone();
  std::thread::spawn(move || loop {
    std::thread::sleep(Duration::from_millis(250));
    if !indexer.state::<Watch>().to_index.lock().unwrap().is_empty() {
      index_changed(&indexer);
    }
  });
}

/// (Re)subscribes to the current watched folders. Called at the start of every full scan, so
/// adding or removing a folder takes effect.
pub fn refresh(app: &AppHandle, roots: &[String]) {
  let watch = app.state::<Watch>();
  if *watch.roots.lock().unwrap() == roots && watch.failed.lock().unwrap().is_empty() {
    return;
  }
  subscribe(&watch, roots, true);
}

fn subscribe(watch: &Watch, roots: &[String], announce: bool) {
  let pending = watch.pending.clone();
  let wanted = watch.check_wanted.clone();
  let handler = move |res: notify::Result<notify::Event>| match res {
    Err(e) => {
      log::warn!("live watching: {e}; checking the folders instead");
      wanted.store(true, Ordering::SeqCst);
    }
    Ok(ev) if ev.need_rescan() => wanted.store(true, Ordering::SeqCst), // the system dropped some reports
    Ok(ev) if matches!(ev.kind, EventKind::Access(_) | EventKind::Other) => {}
    Ok(ev) => pending.lock().unwrap().add(ev.paths),
  };
  let mut watcher = match notify::recommended_watcher(handler) {
    Ok(w) => w,
    Err(e) => {
      log::warn!("live watching unavailable: {e}");
      return;
    }
  };
  let before = watch.failed.lock().unwrap().clone();
  let mut failed = Vec::new();
  for root in roots {
    match watcher.watch(Path::new(root), RecursiveMode::Recursive) {
      Ok(()) if announce || before.contains(root) => log::info!("watching {root}"),
      Ok(()) => {}
      Err(e) => {
        if !before.contains(root) {
          log::warn!("cannot watch {root}: {e} (tried again at the next folder check)");
        }
        failed.push(root.clone());
      }
    }
  }
  *watch.watcher.lock().unwrap() = Some(watcher);
  *watch.failed.lock().unwrap() = failed;
  *watch.roots.lock().unwrap() = roots.to_vec();
}

/// A folder's modification time (on drives that don't keep one, a stamp of its contents), or
/// None when it can't be read.
fn dir_time(dir: &Path) -> Option<i64> {
  let md = std::fs::metadata(dir).ok().filter(|m| m.is_dir())?;
  #[cfg(windows)]
  if !keeps_folder_times(dir) {
    return contents_stamp(dir);
  }
  let t = md.modified().ok()?;
  Some(match t.duration_since(SystemTime::UNIX_EPOCH) {
    Ok(d) => d.as_nanos() as i64,
    Err(e) => -(e.duration().as_nanos() as i64),
  })
}

/// Whether each drive keeps folder times. Asked again at every check: drive letters move around.
#[cfg(windows)]
static FOLDER_TIMES: Mutex<Vec<(std::ffi::OsString, bool)>> = Mutex::new(Vec::new());

#[cfg(windows)]
fn keeps_folder_times(dir: &Path) -> bool {
  let Some(std::path::Component::Prefix(drive)) = dir.components().next() else { return true };
  let drive = drive.as_os_str();
  if let Some((_, keeps)) = FOLDER_TIMES.lock().unwrap().iter().find(|(d, _)| d == drive) {
    return *keeps;
  }
  let keeps = scanner::has_folder_times(dir);
  FOLDER_TIMES.lock().unwrap().push((drive.to_os_string(), keeps));
  keeps
}

/// Stands in for a folder's modification time: the names, sizes and times of what is in it.
#[cfg(any(windows, test))]
fn contents_stamp(dir: &Path) -> Option<i64> {
  use std::hash::{Hash, Hasher};
  let mut stamp = 0u64;
  for e in std::fs::read_dir(dir).ok()?.filter_map(Result::ok) {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    e.file_name().hash(&mut h);
    // A folder inside has its own stamp; only its name counts here.
    if let Some(md) = e.metadata().ok().filter(|m| !m.is_dir()) {
      (md.len(), md.modified().ok()).hash(&mut h);
    }
    stamp = stamp.wrapping_add(h.finish()); // whatever order they come in
  }
  Some(stamp as i64)
}

/// Remembers a folder that is about to be listed (the time is taken first, so a change made
/// while it is being listed is still noticed).
pub fn note(known: &Known, dir: &Path) {
  if let Some(t) = dir_time(dir) {
    known.lock().unwrap().insert(dir.to_path_buf(), t);
  }
}

/// `note` for the full scan.
pub fn note_scanned(app: &AppHandle, dir: &Path) {
  note(&app.state::<Watch>().known, dir);
}

/// The full scan starts or stops listing folders.
pub fn set_listing(app: &AppHandle, on: bool) {
  let watch = app.state::<Watch>();
  let mut p = watch.pending.lock().unwrap();
  p.listing = on;
  if !on {
    let later = std::mem::take(&mut p.later);
    if !later.is_empty() {
      p.add(later);
    }
    drop(p);
    *watch.last_check.lock().unwrap() = Some((Instant::now(), Duration::ZERO)); // it saw every folder
  }
}

// ---------------------------------------------------------------------------------------------
// The light check
// ---------------------------------------------------------------------------------------------

/// The user switched to or away from Picaluma's window. Coming back from Explorer or Finder is
/// when a change is expected to show.
pub fn window_focused(app: &AppHandle, focused: bool) {
  let Some(watch) = app.try_state::<Watch>() else { return };
  watch.active.store(focused, Ordering::SeqCst);
  if focused && gap_over(*watch.last_check.lock().unwrap(), 20) {
    watch.check_wanted.store(true, Ordering::SeqCst);
  }
}

/// Slow drives are checked less often: the pause is at least `times` the last check's length.
fn gap_over(last: Option<(Instant, Duration)>, times: u32) -> bool {
  last.is_some_and(|(at, took)| at.elapsed() >= CHECK_GAP.max(took * times))
}

fn check_due(watch: &Watch) -> bool {
  if watch.checking.load(Ordering::SeqCst) || watch.pending.lock().unwrap().listing {
    return false;
  }
  let last = *watch.last_check.lock().unwrap();
  if watch.check_wanted.load(Ordering::SeqCst) && gap_over(last, 5) {
    return true;
  }
  let every = if watch.active.load(Ordering::SeqCst) { CHECK_ACTIVE } else { CHECK_BACKGROUND };
  last.is_some_and(|(at, took)| at.elapsed() >= every.max(took * 50))
}

fn spawn_check(app: &AppHandle) {
  let watch = app.state::<Watch>();
  watch.checking.store(true, Ordering::SeqCst);
  watch.check_wanted.store(false, Ordering::SeqCst);
  let app = app.clone();
  std::thread::spawn(move || {
    let watch = app.state::<Watch>();
    let started = Instant::now();
    let roots = watch.roots.lock().unwrap().clone();
    #[cfg(windows)]
    FOLDER_TIMES.lock().unwrap().clear();
    // Windows gives up on a folder for good after an error (a network drive that went away),
    // without saying so; watching again costs next to nothing.
    let back = watch.failed.lock().unwrap().iter().any(|r| Path::new(r).is_dir());
    if cfg!(windows) || back {
      subscribe(&watch, &roots, false);
    }
    let found = changed_folders(&watch.known, &roots);
    let took = started.elapsed();
    if !found.is_empty() {
      log::info!("folder check: {} changed in {took:?}", found.len());
      let mut p = watch.pending.lock().unwrap();
      p.add(found);
      p.now = true;
    }
    *watch.last_check.lock().unwrap() = Some((Instant::now(), took));
    watch.checking.store(false, Ordering::SeqCst);
  });
}

/// Folders whose modification time differs from when they were last read, and watched folders
/// never read (their drive wasn't connected). A folder that can't be read is left alone: if it
/// was removed, the folder it was in has changed; if its drive is away, it will be back.
fn changed_folders(known: &Known, roots: &[String]) -> Vec<PathBuf> {
  let roots: Vec<&Path> = roots.iter().map(Path::new).filter(|r| r.is_dir()).collect();
  let mut unread: Vec<PathBuf> = Vec::new();
  let all: Vec<(PathBuf, i64)> = {
    let known = known.lock().unwrap();
    unread.extend(roots.iter().filter(|r| !known.contains_key(**r)).map(|r| r.to_path_buf()));
    known.iter().filter(|(p, _)| roots.iter().any(|r| p.starts_with(r))).map(|(p, t)| (p.clone(), *t)).collect()
  };
  let Ok(pool) = rayon::ThreadPoolBuilder::new().num_threads(4).thread_name(|i| format!("check-{i}")).build() else { return unread };
  let mut changed: Vec<PathBuf> =
    pool.install(|| all.into_par_iter().filter(|(p, t)| dir_time(p).is_some_and(|now| now != *t)).map(|(p, _)| p).collect());
  changed.append(&mut unread);
  changed
}

// ---------------------------------------------------------------------------------------------
// Handling changes
// ---------------------------------------------------------------------------------------------

/// What to do about a set of changed paths.
#[derive(Default)]
struct Plan {
  sidecars: Vec<PathBuf>,
  /// Folders removed or moved away.
  gone: HashSet<PathBuf>,
  /// New folders: listed with everything inside.
  trees: BTreeSet<PathBuf>,
  /// Folders whose own files changed: only that folder is listed.
  dirs: BTreeSet<PathBuf>,
  /// Folders the running listing hasn't reached yet.
  later: HashSet<PathBuf>,
}

impl Plan {
  fn is_empty(&self) -> bool {
    self.sidecars.is_empty() && self.gone.is_empty() && self.trees.is_empty() && self.dirs.is_empty()
  }

  fn new_folder(&mut self, dir: PathBuf, listing: bool) {
    if listing {
      self.later.insert(dir.clone());
      self.dirs.insert(dir); // its own pictures already
    } else {
      self.trees.insert(dir);
    }
  }
}

fn plan(known: &Known, paths: HashSet<PathBuf>, roots: &[String], excluded: &[String], listing: bool) -> Plan {
  let is_known = |p: &Path| known.lock().unwrap().contains_key(p);
  let mut plan = Plan::default();
  let mut reachable: HashMap<String, bool> = HashMap::new();
  // Known folders to read again: their files, and which folders are in them.
  let mut look: HashSet<PathBuf> = HashSet::new();
  for p in paths {
    let Some(root) = scanner::root_of(&p, roots) else { continue };
    // A drive that went away takes nothing out of the library.
    if !*reachable.entry(root.to_string()).or_insert_with(|| Path::new(root).is_dir()) || !scanner::is_watched(&p, roots, excluded) {
      continue;
    }
    if p.is_dir() {
      // Any change inside a folder is also reported for the folder itself, so a known folder is
      // read again only when its time changed, and never with everything below it.
      let time = known.lock().unwrap().get(&p).copied();
      match time {
        Some(t) if dir_time(&p) == Some(t) => {}
        Some(_) => {
          look.insert(p);
        }
        None => plan.new_folder(p, listing),
      }
      continue;
    }
    let exists = p.exists();
    if !exists && (is_known(&p) || (listing && !scanner::is_image(&p))) {
      plan.gone.insert(p);
      continue;
    }
    let sidecar = crate::xmp::is_sidecar(&p);
    if !sidecar && !scanner::is_image(&p) {
      continue; // other files (partial downloads, documents) don't matter
    }
    if let Some(parent) = p.parent().filter(|d| d.is_dir()) {
      if is_known(parent) {
        look.insert(parent.to_path_buf());
      } else {
        plan.new_folder(parent.to_path_buf(), listing);
      }
    }
    if sidecar {
      plan.sidecars.push(p); // read again with the folder's next indexing
    }
  }
  look.retain(|dir| {
    let Some(time) = dir_time(dir) else { return false };
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    for e in entries.filter_map(Result::ok).filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
      let sub = e.path();
      if !is_known(&sub) && !scanner::skip_dir(&sub) && !scanner::is_excluded(&sub, excluded) {
        plan.new_folder(sub, listing);
      }
    }
    known.lock().unwrap().insert(dir.clone(), time);
    plan.dirs.insert(dir.clone());
    true
  });
  if !look.is_empty() {
    let inside: Vec<PathBuf> = known.lock().unwrap().keys().filter(|k| k.parent().is_some_and(|d| look.contains(d))).cloned().collect();
    plan.gone.extend(inside.into_iter().filter(|k| !k.exists()));
  }
  // A new folder inside a new folder is listed with it.
  let trees = plan.trees.clone();
  plan.trees.retain(|t| !t.ancestors().skip(1).any(|a| trees.contains(a)));
  plan.dirs.retain(|d| !d.ancestors().any(|a| trees.contains(a)));
  plan
}

/// Brings the library up to date with a plan. Returns the folders with pictures to index.
fn carry_out(db: &Arc<Mutex<Connection>>, known: &Known, plan: &Plan, excluded: &[String]) -> Vec<PathBuf> {
  for s in &plan.sidecars {
    crate::xmp::sidecar_changed(db, s);
  }
  if !plan.gone.is_empty() {
    for dir in &plan.gone {
      scanner::forget_tree(db, dir);
    }
    known.lock().unwrap().retain(|k, _| !k.ancestors().any(|a| plan.gone.contains(a)));
  }
  let mut listed = Vec::new();
  for tree in &plan.trees {
    listed.extend(scanner::list_tree(db, tree, excluded, known));
  }
  for dir in &plan.dirs {
    if let Err(e) = scanner::list_folder(db, dir) {
      log::warn!("list {}: {e}", dir.display());
    }
    listed.push(dir.clone());
  }
  listed
}

/// Lists the folders the changed paths belong to and queues their new pictures for indexing.
fn process(app: &AppHandle, paths: HashSet<PathBuf>) {
  let db = app.state::<AppState>().db.clone();
  let watch = app.state::<Watch>();
  let started = Instant::now();
  let (roots, excluded) = scanner::load_roots(&db);
  let listing = watch.pending.lock().unwrap().listing;
  let mut plan = plan(&watch.known, paths, &roots, &excluded, listing);
  if !plan.later.is_empty() {
    let mut p = watch.pending.lock().unwrap();
    let later = std::mem::take(&mut plan.later);
    if p.listing {
      p.later.extend(later);
    } else {
      p.add(later); // the listing finished meanwhile
    }
  }
  if plan.is_empty() {
    return;
  }
  let listed = carry_out(&db, &watch.known, &plan, &excluded);
  let _ = app.emit("library-changed", ());
  log::info!(
    "live update: {} folders, {} new, {} gone in {:?}",
    plan.dirs.len(),
    plan.trees.len(),
    plan.gone.len(),
    started.elapsed()
  );
  watch.to_index.lock().unwrap().extend(listed);
}

/// Indexes the queued folders, with the scanning pop-up's progress unless a full scan shows its own.
fn index_changed(app: &AppHandle) {
  let db = app.state::<AppState>().db.clone();
  let watch = app.state::<Watch>();
  let mut progress = ScanProgress { scanning: true, phase: "indexing".into(), ..Default::default() };
  let mut last_emit = Instant::now();
  let mut shown = false;
  loop {
    let Some(dir) = watch.to_index.lock().unwrap().pop_first() else { break };
    let Some(id) = scanner::folder_id(&db, &dir) else { continue };
    progress.current = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    scanner::index_folder(app, &db, id, true, |done, total| {
      if done == 0 {
        progress.to_index += total;
      } else {
        progress.indexed += done;
      }
      if last_emit.elapsed() >= Duration::from_millis(750) {
        last_emit = Instant::now();
        if !scanner::is_scanning(app) {
          shown = true;
          let _ = app.emit("scan-progress", progress.clone());
        }
        let _ = app.emit("library-changed", ());
      }
    });
  }
  if shown && !scanner::is_scanning(app) {
    let _ = app.emit("scan-progress", ScanProgress::default());
  }
  let _ = app.emit("library-changed", ());
}

#[cfg(test)]
mod tests {
  use super::*;

  struct Lib {
    root: PathBuf,
    roots: Vec<String>,
    db: Arc<Mutex<Connection>>,
    known: Known,
  }

  impl Lib {
    fn new(tag: &str) -> Lib {
      let d = std::env::temp_dir().join(format!("picaluma-watch-{tag}-{}", std::process::id()));
      let _ = std::fs::remove_dir_all(&d);
      std::fs::create_dir_all(d.join("Pictures")).unwrap();
      // FSEvents reports real paths, and the Mac's temp folder is a link.
      let d = if cfg!(windows) { d } else { d.canonicalize().unwrap() };
      let root = d.join("Pictures");
      let db = Arc::new(Mutex::new(crate::db::open(&d.join("library.db")).unwrap()));
      Lib { roots: vec![root.to_string_lossy().into_owned()], root, db, known: Default::default() }
    }

    fn add(&self, path: &str) {
      let p = self.root.join(path);
      std::fs::create_dir_all(p.parent().unwrap()).unwrap();
      std::fs::write(p, b"not empty").unwrap();
    }

    fn list(&self) {
      scanner::list_tree(&self.db, &self.root, &[], &self.known);
    }

    fn update(&self, paths: impl IntoIterator<Item = PathBuf>) -> Plan {
      let plan = plan(&self.known, paths.into_iter().collect(), &self.roots, &[], false);
      carry_out(&self.db, &self.known, &plan, &[]);
      plan
    }

    fn check(&self) -> Plan {
      self.update(changed_folders(&self.known, &self.roots))
    }

    /// The library's pictures, as paths inside the watched folder.
    fn photos(&self) -> Vec<String> {
      let conn = self.db.lock().unwrap();
      let mut stmt = conn.prepare("SELECT path FROM photos ORDER BY path").unwrap();
      let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
      rows.map(|p| Path::new(&p.unwrap()).strip_prefix(&self.root).unwrap().to_string_lossy().replace('\\', "/")).collect()
    }
  }

  /// File times can be coarse; a change right after listing must still get a new one.
  fn pause() {
    std::thread::sleep(Duration::from_millis(30));
  }

  #[test]
  fn check_finds_changes_that_were_never_reported() {
    let l = Lib::new("check");
    l.add("Trip/Day 1/a.jpg");
    l.add("Party/b.jpg");
    l.list();
    assert!(changed_folders(&l.known, &l.roots).is_empty(), "nothing changed");
    pause();
    std::fs::rename(l.root.join("Trip"), l.root.join("Holiday")).unwrap();
    l.add("Party/c.jpg");
    l.add("New/Inside/d.jpg");
    l.check();
    assert_eq!(l.photos(), ["Holiday/Day 1/a.jpg", "New/Inside/d.jpg", "Party/b.jpg", "Party/c.jpg"]);
    assert!(changed_folders(&l.known, &l.roots).is_empty(), "up to date after the check");
    pause();
    std::fs::remove_dir_all(l.root.join("New")).unwrap();
    std::fs::remove_file(l.root.join("Party/b.jpg")).unwrap();
    l.check();
    assert_eq!(l.photos(), ["Holiday/Day 1/a.jpg", "Party/c.jpg"]);
  }

  #[test]
  fn a_touched_folder_is_not_listed_with_everything_below_it() {
    let l = Lib::new("shallow");
    l.add("Trip/Day 1/a.jpg");
    l.add("Trip/cover.jpg");
    l.list();
    assert!(l.update([l.root.clone(), l.root.join("Trip")]).is_empty(), "reported, but nothing in it changed");
    pause();
    l.add("Trip/new.jpg");
    let plan = l.update([l.root.join("Trip"), l.root.join("Trip/new.jpg")]);
    assert!(plan.trees.is_empty());
    assert_eq!(plan.dirs.iter().collect::<Vec<_>>(), [&l.root.join("Trip")]);
    assert_eq!(l.photos().len(), 3);
    std::fs::write(l.root.join("Trip/notes.tmp"), b"x").unwrap();
    std::fs::remove_file(l.root.join("Trip/notes.tmp")).unwrap();
    assert!(l.update([l.root.join("Trip/notes.tmp")]).is_empty(), "other files don't matter");
  }

  #[test]
  fn a_drive_that_went_away_keeps_its_pictures() {
    let l = Lib::new("offline");
    l.add("Trip/a.jpg");
    l.list();
    let away = l.root.with_file_name("Away");
    std::fs::rename(&l.root, &away).unwrap();
    assert!(l.check().is_empty());
    assert!(l.update([l.root.join("Trip"), l.root.join("Trip/a.jpg")]).is_empty());
    assert_eq!(l.photos(), ["Trip/a.jpg"]);
    std::fs::write(away.join("Trip/b.jpg"), b"added elsewhere").unwrap();
    std::fs::rename(&away, &l.root).unwrap();
    l.check();
    assert_eq!(l.photos(), ["Trip/a.jpg", "Trip/b.jpg"], "back again, with what changed meanwhile");
  }

  #[test]
  fn during_a_listing_new_folders_are_looked_at_again_later() {
    let l = Lib::new("listing");
    l.add("Trip/a.jpg");
    l.add("Trip/Day 1/b.jpg");
    let trip = l.root.join("Trip");
    let plan = plan(&l.known, HashSet::from([trip.clone()]), &l.roots, &[], true);
    carry_out(&l.db, &l.known, &plan, &[]);
    assert!(plan.trees.is_empty() && plan.later.contains(&trip));
    assert_eq!(l.photos(), ["Trip/a.jpg"]);
    l.update(plan.later);
    assert_eq!(l.photos(), ["Trip/Day 1/b.jpg", "Trip/a.jpg"]);
  }

  #[test]
  fn contents_stamp_stands_in_for_a_folder_time() {
    let l = Lib::new("stamp");
    l.add("Trip/a.jpg");
    l.add("Trip/Day 1/b.jpg");
    let trip = l.root.join("Trip");
    let mut seen = vec![contents_stamp(&trip).unwrap()];
    l.add("Trip/Day 1/c.jpg");
    assert_eq!(contents_stamp(&trip), Some(seen[0]), "inside Day 1, not in Trip itself");
    l.add("Trip/d.jpg");
    seen.push(contents_stamp(&trip).unwrap());
    std::fs::rename(trip.join("Day 1"), trip.join("Day 2")).unwrap();
    seen.push(contents_stamp(&trip).unwrap());
    std::fs::write(trip.join("a.jpg"), b"a longer picture").unwrap();
    seen.push(contents_stamp(&trip).unwrap());
    std::fs::remove_file(trip.join("d.jpg")).unwrap();
    seen.push(contents_stamp(&trip).unwrap());
    let n = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), n, "every change gives a new stamp");
    assert_eq!(contents_stamp(&l.root.join("missing")), None);
  }

  #[test]
  fn changes_that_never_stop_are_still_handled() {
    let mut p = Pending::default();
    p.add([PathBuf::from("a")]);
    assert!(p.take().is_empty(), "waits for things to settle");
    let Some(old) = Instant::now().checked_sub(MAX_WAIT) else { return };
    p.first = Some(old);
    p.add([PathBuf::from("b")]);
    assert_eq!(p.take().len(), 2);
    assert!(p.first.is_none() && p.take().is_empty());
  }

  /// The real thing: the operating system's own reports, for files and folder names.
  #[test]
  fn live_reports_update_the_library() {
    let l = Lib::new("live");
    l.add("Trip/a.jpg");
    l.list();
    let watch = Watch::default();
    subscribe(&watch, &l.roots, false);
    assert!(watch.failed.lock().unwrap().is_empty());
    std::thread::sleep(Duration::from_millis(500));
    l.add("Trip/b.jpg");
    std::fs::rename(l.root.join("Trip"), l.root.join("Holiday")).unwrap();
    l.add("New/Inside/c.jpg");
    let want = ["Holiday/a.jpg", "Holiday/b.jpg", "New/Inside/c.jpg"];
    let started = Instant::now();
    while l.photos() != want && started.elapsed() < Duration::from_secs(20) {
      std::thread::sleep(Duration::from_millis(100));
      let ready = watch.pending.lock().unwrap().take();
      l.update(ready);
    }
    assert_eq!(l.photos(), want);
  }

  /// PICALUMA_CHECK_DIR=folder: how long a listing, a check and one touched folder take.
  #[test]
  #[ignore]
  fn check_speed() {
    let Ok(dir) = std::env::var("PICALUMA_CHECK_DIR") else { return };
    let mut l = Lib::new("speed");
    l.root = PathBuf::from(&dir);
    l.roots = vec![dir];
    let t = Instant::now();
    l.list();
    println!("listed {} folders in {:?}", l.known.lock().unwrap().len(), t.elapsed());
    for _ in 0..3 {
      let t = Instant::now();
      let n = changed_folders(&l.known, &l.roots).len();
      println!("check: {n} changed in {:?}", t.elapsed());
    }
    l.known.lock().unwrap().insert(l.root.clone(), 0);
    let t = Instant::now();
    let plan = l.update([l.root.clone()]);
    println!("top folder touched: {} listed, {} new in {:?}", plan.dirs.len(), plan.trees.len(), t.elapsed());
  }
}
