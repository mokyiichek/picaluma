//! Dropbox, read only: signing in, listing folders, thumbnails (many per request) and pictures.

use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::remote::{local_secs, Item, DROPBOX};

/// Picaluma's Dropbox app. It identifies the app and isn't a secret: signing in uses PKCE.
/// Builds from other sources set their own in PICALUMA_DROPBOX_KEY.
pub const APP_KEY: Option<&str> = option_env!("PICALUMA_DROPBOX_KEY");
/// Thumbnails per request (Dropbox's limit) and requests at a time.
const THUMBS_PER_CALL: usize = 25;
const THUMB_CALLS: usize = 4;
const SCOPES: &str = "account_info.read files.metadata.read files.content.read";

type Done = Box<dyn FnOnce(Result<Vec<u8>, String>) + Send>;

pub struct Dropbox {
  agent: ureq::Agent,
  key: String,
  api: String,
  content: String,
  /// The long-lived sign-in, and the hourly key made from it with its end.
  refresh: Mutex<Option<String>>,
  access: Mutex<Option<(String, Instant)>>,
  verifier: Mutex<Option<(String, String)>>,
  thumbs: Mutex<Vec<(String, Done)>>,
  wanted: Condvar,
}

#[derive(Debug, PartialEq)]
pub enum Fail {
  /// Dropbox no longer knows the listing's position: list the folder afresh.
  Reset,
  /// Access was withdrawn: sign in again.
  SignedOut,
  Other(String),
}

impl std::fmt::Display for Fail {
  fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
    match self {
      Fail::Reset => write!(f, "Dropbox asked to list the folder again"),
      Fail::SignedOut => write!(f, "Dropbox needs you to sign in again"),
      Fail::Other(e) => write!(f, "{e}"),
    }
  }
}

/// One page of a listing.
#[derive(Debug, Default)]
pub struct Page {
  pub items: Vec<Item>,
  pub deleted: Vec<String>,
  pub cursor: String,
  pub more: bool,
}

#[derive(Deserialize)]
struct Entry {
  #[serde(rename = ".tag")]
  tag: String,
  #[serde(default)]
  name: String,
  #[serde(default)]
  path_lower: String,
  #[serde(default)]
  path_display: String,
  #[serde(default)]
  size: i64,
  #[serde(default)]
  client_modified: String,
  #[serde(default)]
  server_modified: String,
}

#[derive(Deserialize)]
struct Listing {
  entries: Vec<Entry>,
  cursor: String,
  has_more: bool,
}

impl Dropbox {
  pub fn new(key: &str, refresh: Option<String>) -> Arc<Self> {
    Self::at(key, refresh, "https://api.dropboxapi.com", "https://content.dropboxapi.com")
  }

  fn at(key: &str, refresh: Option<String>, api: &str, content: &str) -> Arc<Self> {
    let agent = ureq::AgentBuilder::new()
      .timeout_connect(Duration::from_secs(15))
      .timeout_read(Duration::from_secs(60))
      .max_idle_connections_per_host(THUMB_CALLS + 2)
      .build();
    let me = Arc::new(Dropbox {
      agent,
      key: key.into(),
      api: api.into(),
      content: content.into(),
      refresh: Mutex::new(refresh),
      access: Mutex::new(None),
      verifier: Mutex::new(None),
      thumbs: Mutex::new(Vec::new()),
      wanted: Condvar::new(),
    });
    for i in 0..THUMB_CALLS {
      let me = me.clone();
      std::thread::Builder::new().name(format!("dropbox-{i}")).spawn(move || me.thumb_worker()).expect("spawn Dropbox worker");
    }
    me
  }

  pub fn signed_in(&self) -> bool {
    self.refresh.lock().unwrap().is_some()
  }

  // ----- signing in (OAuth with PKCE) -----

  fn redirect(&self) -> String {
    format!("db-{}://2/token", self.key)
  }

  /// The page to open in the browser.
  pub fn sign_in_url(&self) -> Result<String, String> {
    let verifier = random_text()?;
    let state = random_text()?;
    let url = format!(
      "https://www.dropbox.com/oauth2/authorize?client_id={}&response_type=code&token_access_type=offline&code_challenge_method=S256&code_challenge={}&state={state}&redirect_uri={}&scope={}",
      self.key,
      challenge(&verifier),
      encode(&self.redirect()),
      encode(SCOPES)
    );
    *self.verifier.lock().unwrap() = Some((verifier, state));
    Ok(url)
  }

  /// The browser came back with `db-<key>://2/token?code=…&state=…`. Returns the long-lived key.
  pub fn finish_sign_in(&self, url: &str) -> Result<String, String> {
    let query = url.split_once('?').map(|q| q.1).unwrap_or("");
    let get = |k: &str| query.split('&').find_map(|kv| kv.strip_prefix(k)?.strip_prefix('=')).map(str::to_string);
    let (verifier, state) = self.verifier.lock().unwrap().take().ok_or("Picaluma wasn't signing in")?;
    if get("state").as_deref() != Some(state.as_str()) {
      return Err("this isn't the answer to Picaluma's sign-in".into());
    }
    let code = get("code").ok_or("the sign-in was cancelled")?;
    let redirect = self.redirect();
    let answer = self
      .agent
      .post(&format!("{}/oauth2/token", self.api))
      .send_form(&[("grant_type", "authorization_code"), ("code", &code), ("code_verifier", &verifier), ("client_id", &self.key), ("redirect_uri", &redirect)])
      .map_err(|e| said(e).to_string())?;
    let v: Value = answer.into_json().map_err(|e| e.to_string())?;
    let refresh = v["refresh_token"].as_str().ok_or("Dropbox gave no sign-in")?.to_string();
    *self.refresh.lock().unwrap() = Some(refresh.clone());
    self.keep_access(&v);
    Ok(refresh)
  }

  pub fn sign_out(&self) {
    let _ = self.post("/2/auth/token/revoke", &Value::Null);
    *self.refresh.lock().unwrap() = None;
    *self.access.lock().unwrap() = None;
  }

  fn keep_access(&self, v: &Value) -> Option<String> {
    let token = v["access_token"].as_str()?.to_string();
    let life = v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(300);
    *self.access.lock().unwrap() = Some((token.clone(), Instant::now() + Duration::from_secs(life)));
    Some(token)
  }

  /// The current key, renewed when it has run out. One renewal at a time.
  fn token(&self) -> Result<String, Fail> {
    if let Some((t, end)) = self.access.lock().unwrap().as_ref() {
      if Instant::now() < *end {
        return Ok(t.clone());
      }
    }
    let refresh = self.refresh.lock().unwrap();
    let Some(r) = refresh.as_ref() else { return Err(Fail::SignedOut) };
    if let Some((t, end)) = self.access.lock().unwrap().as_ref() {
      if Instant::now() < *end {
        return Ok(t.clone()); // another thread renewed it meanwhile
      }
    }
    let answer = self
      .agent
      .post(&format!("{}/oauth2/token", self.api))
      .send_form(&[("grant_type", "refresh_token"), ("refresh_token", r), ("client_id", &self.key)])
      .map_err(|e| match e {
        ureq::Error::Status(400 | 401, _) => Fail::SignedOut,
        e => said(e),
      })?;
    let v: Value = answer.into_json().map_err(|e| Fail::Other(e.to_string()))?;
    self.keep_access(&v).ok_or(Fail::SignedOut)
  }

  // ----- calls -----

  /// Runs a request, renewing the key once if it was refused and waiting when asked to slow down.
  fn call(&self, send: impl Fn(&str) -> Result<ureq::Response, ureq::Error>) -> Result<ureq::Response, Fail> {
    let mut renewed = false;
    for attempt in 0..5u64 {
      match send(&self.token()?) {
        Ok(r) => return Ok(r),
        Err(ureq::Error::Status(401, _)) if !renewed => {
          renewed = true;
          *self.access.lock().unwrap() = None;
        }
        Err(ureq::Error::Status(401, _)) => return Err(Fail::SignedOut),
        Err(ureq::Error::Status(429 | 503, r)) => {
          let wait = r.header("Retry-After").and_then(|s| s.parse().ok()).unwrap_or(1 + attempt);
          std::thread::sleep(Duration::from_secs(wait.min(30)));
        }
        Err(ureq::Error::Transport(e)) if attempt >= 2 => return Err(Fail::Other(e.to_string())),
        Err(ureq::Error::Transport(_)) => std::thread::sleep(Duration::from_millis(400 << attempt)),
        Err(e) => return Err(said(e)),
      }
    }
    Err(Fail::Other("Dropbox is busy. Please try again later.".into()))
  }

  fn post(&self, path: &str, body: &Value) -> Result<Value, Fail> {
    let url = format!("{}{path}", self.api);
    let r = self.call(|t| self.agent.post(&url).set("Authorization", &format!("Bearer {t}")).send_json(body))?;
    r.into_json().or(Ok(Value::Null))
  }

  /// A call that answers with a file's bytes.
  fn bytes(&self, path: &str, arg: &Value) -> Result<Vec<u8>, Fail> {
    let url = format!("{}{path}", self.content);
    let arg = ascii_json(arg);
    let r = self.call(|t| self.agent.post(&url).set("Authorization", &format!("Bearer {t}")).set("Dropbox-API-Arg", &arg).call())?;
    let mut out = Vec::new();
    r.into_reader().read_to_end(&mut out).map_err(|e| Fail::Other(e.to_string()))?;
    Ok(out)
  }

  pub fn account(&self) -> Result<String, Fail> {
    let v = self.post("/2/users/get_current_account", &Value::Null)?;
    Ok(v["email"].as_str().or(v["name"]["display_name"].as_str()).unwrap_or_default().to_string())
  }

  /// The folders inside a folder ("" is the top), by name: (path, name).
  pub fn folders(&self, path: &str) -> Result<Vec<(String, String)>, Fail> {
    let mut v = self.post("/2/files/list_folder", &json!({ "path": path, "limit": 2000 }))?;
    let mut out = Vec::new();
    loop {
      let page: Listing = serde_json::from_value(v).map_err(|e| Fail::Other(e.to_string()))?;
      out.extend(page.entries.into_iter().filter(|e| e.tag == "folder").map(|e| (e.path_lower, e.name)));
      if !page.has_more {
        break;
      }
      v = self.post("/2/files/list_folder/continue", &json!({ "cursor": page.cursor }))?;
    }
    out.sort_by_key(|f| f.1.to_lowercase());
    Ok(out)
  }

  /// The next page of a folder and everything below it: from the start, or on from a cursor
  /// (which also gives only what changed since).
  pub fn page(&self, folder: &str, cursor: Option<&str>) -> Result<Page, Fail> {
    let v = match cursor {
      Some(c) => self.post("/2/files/list_folder/continue", &json!({ "cursor": c }))?,
      None => self.post("/2/files/list_folder", &json!({ "path": folder, "recursive": true, "limit": 2000 }))?,
    };
    let listing: Listing = serde_json::from_value(v).map_err(|e| Fail::Other(e.to_string()))?;
    let mut page = Page { cursor: listing.cursor, more: listing.has_more, ..Default::default() };
    for e in listing.entries {
      match e.tag.as_str() {
        "file" if shown(&e.name) => page.items.push(item(e)),
        "deleted" => page.deleted.push(format!("{DROPBOX}{}", e.path_lower)),
        _ => {}
      }
    }
    Ok(page)
  }

  /// A picture for the screen, made by Dropbox (JPEG, up to 2048 px).
  pub fn screen_picture(&self, path: &str) -> Result<Vec<u8>, Fail> {
    let arg = json!({ "resource": { ".tag": "path", "path": path }, "format": "jpeg", "size": "w2048h1536", "mode": "fitone_bestfit" });
    self.bytes("/2/files/get_thumbnail_v2", &arg)
  }

  pub fn original(&self, path: &str) -> Result<Vec<u8>, Fail> {
    self.bytes("/2/files/download", &json!({ "path": path }))
  }

  /// An address a player can stream a movie from (good for four hours).
  pub fn stream_url(&self, path: &str) -> Result<String, Fail> {
    let v = self.post("/2/files/get_temporary_link", &json!({ "path": path }))?;
    v["link"].as_str().map(str::to_string).ok_or(Fail::Other("Dropbox gave no address".into()))
  }

  // ----- thumbnails -----

  /// Asks for a thumbnail. The newest requests go first, up to 25 together.
  pub fn thumb(&self, path: String, done: Done) {
    self.thumbs.lock().unwrap().push((path, done));
    self.wanted.notify_one();
  }

  fn thumb_worker(&self) {
    loop {
      {
        let mut q = self.thumbs.lock().unwrap();
        while q.is_empty() {
          q = self.wanted.wait(q).unwrap();
        }
      }
      // A screenful is asked for picture by picture; a moment's wait puts it in one request.
      std::thread::sleep(Duration::from_millis(12));
      let batch: Vec<(String, Done)> = {
        let mut q = self.thumbs.lock().unwrap();
        let from = q.len().saturating_sub(THUMBS_PER_CALL);
        q.split_off(from)
      };
      if !batch.is_empty() {
        self.fetch_thumbs(batch);
      }
    }
  }

  fn fetch_thumbs(&self, batch: Vec<(String, Done)>) {
    let entries: Vec<Value> = batch.iter().map(|(p, _)| json!({ "path": p, "format": "jpeg", "size": "w480h320", "mode": "fitone_bestfit" })).collect();
    let body = json!({ "entries": entries });
    let url = format!("{}/2/files/get_thumbnail_batch", self.content);
    let answer = self
      .call(|t| self.agent.post(&url).set("Authorization", &format!("Bearer {t}")).send_json(&body))
      .and_then(|r| r.into_json::<Value>().map_err(|e| Fail::Other(e.to_string())));
    match answer {
      Ok(v) => {
        for (i, (_, done)) in batch.into_iter().enumerate() {
          let e = &v["entries"][i];
          let bytes = e["thumbnail"].as_str().and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok());
          done(bytes.ok_or_else(|| format!("no thumbnail: {}", e["failure"][".tag"].as_str().unwrap_or("unknown"))));
        }
      }
      Err(e) => {
        for (_, done) in batch {
          done(Err(e.to_string()));
        }
      }
    }
  }
}

fn shown(name: &str) -> bool {
  let p = PathBuf::from(name);
  !crate::formats::is_temp_file(&p) && crate::formats::is_media(&p) && !matches!(crate::formats::kind(name), crate::formats::Kind::Pdf | crate::formats::Kind::Office)
}

fn item(e: Entry) -> Item {
  let folder = e.path_lower.rsplit_once('/').map(|p| p.0).unwrap_or("");
  let shown = e.path_display.rsplit_once('/').map(|p| p.0).unwrap_or("");
  let secs = |s: &str| chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| local_secs(d.timestamp()));
  Item {
    path: format!("{DROPBOX}{}", e.path_lower),
    name: e.name,
    folder: format!("{DROPBOX}{}", if folder.is_empty() { "/" } else { folder }),
    folder_name: shown.rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or("Dropbox").to_string(),
    size: e.size,
    mtime: secs(&e.server_modified).unwrap_or(0),
    taken: secs(&e.client_modified),
    ..Default::default()
  }
}

fn said(e: ureq::Error) -> Fail {
  match e {
    ureq::Error::Status(code, r) => {
      let text = r.into_string().unwrap_or_default();
      if code == 409 && text.contains("reset") {
        return Fail::Reset;
      }
      let summary = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["error_summary"].as_str().or(v["error_description"].as_str()).map(str::to_string));
      Fail::Other(format!("Dropbox said no ({code}): {}", summary.unwrap_or_else(|| text.chars().take(120).collect())))
    }
    ureq::Error::Transport(e) => Fail::Other(e.to_string()),
  }
}

/// JSON for an HTTP header: names in other scripts must be written as \u escapes.
fn ascii_json(v: &Value) -> String {
  let mut out = String::new();
  for c in v.to_string().chars() {
    if c.is_ascii() && c != '\u{7f}' {
      out.push(c);
    } else {
      let mut units = [0u16; 2];
      for u in c.encode_utf16(&mut units) {
        out.push_str(&format!("\\u{u:04x}"));
      }
    }
  }
  out
}

fn encode(s: &str) -> String {
  s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// 43 random characters, from the system's own generator.
fn random_text() -> Result<String, String> {
  let mut b = [0u8; 32];
  std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| e.to_string())?;
  Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b))
}

fn challenge(verifier: &str) -> String {
  use sha2::{Digest, Sha256};
  base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

static OPEN: OnceLock<Option<Arc<Dropbox>>> = OnceLock::new();

/// The app's Dropbox; None when this build has no Dropbox key.
pub fn open(saved: impl FnOnce() -> Option<String>) -> Option<Arc<Dropbox>> {
  OPEN.get_or_init(|| APP_KEY.filter(|k| !k.is_empty()).map(|k| Dropbox::new(k, saved()))).clone()
}

pub fn get() -> Option<Arc<Dropbox>> {
  OPEN.get().cloned().flatten()
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::io::{BufRead, BufReader, Write};
  use std::net::TcpListener;
  use std::sync::mpsc;

  /// A stand-in for Dropbox on this computer: `answer` gets the path and body of each request.
  fn server(answer: impl Fn(&str, &str) -> (u16, String) + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let answer = Arc::new(answer);
    std::thread::spawn(move || {
      for stream in listener.incoming().flatten() {
        let answer = answer.clone();
        std::thread::spawn(move || {
          let mut out = stream.try_clone().unwrap();
          let mut r = BufReader::new(stream);
          loop {
            let mut line = String::new();
            if r.read_line(&mut line).unwrap_or(0) == 0 {
              return;
            }
            let path = line.split(' ').nth(1).unwrap_or("").to_string();
            let mut len = 0;
            loop {
              let mut h = String::new();
              r.read_line(&mut h).unwrap();
              if h.trim().is_empty() {
                break;
              }
              if let Some(v) = h.to_lowercase().strip_prefix("content-length:") {
                len = v.trim().parse().unwrap();
              }
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            let (code, text) = answer(&path, &String::from_utf8_lossy(&body));
            write!(out, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\n\r\n{text}", text.len()).unwrap();
          }
        });
      }
    });
    base
  }

  fn token() -> (u16, String) {
    (200, json!({ "access_token": "a", "expires_in": 14400, "refresh_token": "long" }).to_string())
  }

  // Signing in happens on phones only; Windows has no /dev/urandom.
  #[test]
  #[cfg(unix)]
  fn signing_in_checks_the_answer_is_ours() {
    let base = server(|p, body| {
      assert_eq!(p, "/oauth2/token");
      assert!(body.contains("code=xyz") && body.contains("code_verifier="));
      token()
    });
    let d = Dropbox::at("k", None, &base, &base);
    let url = d.sign_in_url().unwrap();
    let state = url.split("state=").nth(1).unwrap().split('&').next().unwrap().to_string();
    assert!(!d.signed_in());
    assert!(d.finish_sign_in("db-k://2/token?code=xyz&state=other").is_err());
    let url = d.sign_in_url().unwrap();
    let state2 = url.split("state=").nth(1).unwrap().split('&').next().unwrap().to_string();
    assert_ne!(state, state2);
    assert_eq!(d.finish_sign_in(&format!("db-k://2/token?code=xyz&state={state2}")).unwrap(), "long");
    assert!(d.signed_in());
  }

  #[test]
  fn listing_keeps_pictures_and_notes_deletions() {
    let base = server(|p, body| match p {
      "/oauth2/token" => token(),
      "/2/files/list_folder" => {
        assert!(body.contains("\"recursive\":true"));
        let entries = json!([
          { ".tag": "folder", "name": "Trip", "path_lower": "/trip", "path_display": "/Trip" },
          { ".tag": "file", "name": "Beach.JPG", "path_lower": "/trip/beach.jpg", "path_display": "/Trip/Beach.JPG", "size": 5, "client_modified": "2026-05-01T10:00:00Z", "server_modified": "2026-05-02T10:00:00Z" },
          { ".tag": "file", "name": "notes.txt", "path_lower": "/trip/notes.txt", "path_display": "/Trip/notes.txt" }
        ]);
        (200, json!({ "entries": entries, "cursor": "c1", "has_more": true }).to_string())
      }
      "/2/files/list_folder/continue" if body.contains("old") => (409, json!({ "error_summary": "reset/.." }).to_string()),
      _ => (200, json!({ "entries": [{ ".tag": "deleted", "name": "x", "path_lower": "/trip/x.jpg" }], "cursor": "c2", "has_more": false }).to_string()),
    });
    let d = Dropbox::at("k", Some("long".into()), &base, &base);
    let p = d.page("/trip", None).unwrap();
    assert_eq!(p.items.len(), 1);
    let it = &p.items[0];
    assert_eq!((it.path.as_str(), it.name.as_str()), ("dropbox:/trip/beach.jpg", "Beach.JPG"));
    assert_eq!((it.folder.as_str(), it.folder_name.as_str()), ("dropbox:/trip", "Trip"));
    assert!(it.taken < Some(it.mtime));
    let p = d.page("/trip", Some(&p.cursor)).unwrap();
    assert_eq!((p.deleted, p.more), (vec!["dropbox:/trip/x.jpg".to_string()], false));
    assert_eq!(d.page("/trip", Some("old")).unwrap_err(), Fail::Reset);
  }

  #[test]
  fn a_screenful_of_thumbnails_shares_requests() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let base = server(move |p, body| {
      if p == "/oauth2/token" {
        return token();
      }
      seen.fetch_add(1, Ordering::SeqCst);
      let v: Value = serde_json::from_str(body).unwrap();
      let out: Vec<Value> = v["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| match e["path"].as_str().unwrap() {
          "/bad.heic" => json!({ ".tag": "failure", "failure": { ".tag": "unsupported_extension" } }),
          p => json!({ ".tag": "success", "thumbnail": base64::engine::general_purpose::STANDARD.encode(p) }),
        })
        .collect();
      (200, json!({ "entries": out }).to_string())
    });
    let d = Dropbox::at("k", Some("long".into()), &base, &base);
    let (tx, rx) = mpsc::channel();
    for i in 0..50 {
      let tx = tx.clone();
      let path = if i == 7 { "/bad.heic".to_string() } else { format!("/{i}.jpg") };
      d.thumb(path.clone(), Box::new(move |r| tx.send((path, r)).unwrap()));
    }
    for _ in 0..50 {
      let (path, r) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
      match r {
        Ok(b) => assert_eq!(b, path.as_bytes(), "each picture gets its own thumbnail"),
        Err(e) => assert!(path == "/bad.heic" && e.contains("unsupported"), "{path}: {e}"),
      }
    }
    assert!(calls.load(Ordering::SeqCst) <= 6, "{} requests for 50 thumbnails", calls.load(Ordering::SeqCst));
  }

  #[test]
  fn names_in_other_scripts_fit_a_header() {
    assert_eq!(ascii_json(&json!({ "path": "/照片/é😀.jpg" })), r#"{"path":"/\u7167\u7247/\u00e9\ud83d\ude00.jpg"}"#);
    assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
  }
}
