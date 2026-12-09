//! XMP metadata: inside the picture (JPEG APP1, TIFF/DNG/raw tag 700, PNG/HEIC packets) and in
//! sidecar files next to it (`IMG_1234.xmp`, `IMG_1234.CR2.xmp`, as Lightroom, darktable and
//! Capture One write them). A sidecar wins over the copy inside the file.
//!
//! What it brings in: keywords become tags, the description becomes the caption, a rating of 3 or
//! more stars a picture, GPS fills in a missing position, and Lightroom's develop settings
//! (exposure, tone, colour, crop, straighten…) become Picaluma edits. Files are only read.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rayon::prelude::*;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use crate::scanner::ScanProgress;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
/// Bytes searched for a packet in formats without a known place for it (PNG, HEIC, WebP, CR3…).
const SEARCH_BYTES: u64 = 256 * 1024;
/// Packets bigger than this are not metadata we can use.
const MAX_PACKET: usize = 4 * 1024 * 1024;

#[derive(Debug, Default, Clone)]
pub struct Xmp {
  /// xmp:Rating: 1–5 stars, 0 none, -1 rejected.
  pub rating: Option<i64>,
  pub label: String,
  pub title: String,
  pub description: String,
  pub keywords: Vec<String>,
  /// Names on face regions (Metadata Working Group, as Lightroom and digiKam write them, or Windows').
  pub people: Vec<String>,
  /// Camera Raw / Lightroom develop settings (crs:*), simple values only.
  pub crs: HashMap<String, String>,
  /// Point tone curves: master, red, green, blue (pairs 0–255).
  pub curves: [Vec<(f64, f64)>; 4],
  pub gps: Option<(f64, f64)>,
  pub creator_tool: String,
  /// Where it was read from: inside the file, and/or the sidecar's file name.
  pub embedded: bool,
  pub sidecar: Option<String>,
}

impl Xmp {
  /// Anything worth showing or bringing in (most cameras and editors write an XMP packet with
  /// nothing but their name in it).
  pub fn meaningful(&self) -> bool {
    self.rating.is_some_and(|r| r != 0)
      || !self.label.is_empty()
      || !self.title.is_empty()
      || !self.description.is_empty()
      || !self.keywords.is_empty()
      || !self.people.is_empty()
      || self.has_develop()
  }

  pub fn has_develop(&self) -> bool {
    match self.crs.get("HasSettings").map(String::as_str) {
      Some("True") => true,
      Some(_) => false,
      None => ["Exposure2012", "Contrast2012", "Exposure", "HasCrop"].iter().any(|k| self.crs.contains_key(*k)),
    }
  }

  /// Lightroom wrote the settings into this file's pixels already (an exported copy).
  pub fn already_applied(&self) -> bool {
    self.crs.get("AlreadyApplied").is_some_and(|v| v == "True")
  }

  fn num(&self, key: &str) -> f64 {
    self.crs.get(key).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.0)
  }

  /// A sidecar's values win over the file's own.
  fn merge(mut self, side: Xmp) -> Xmp {
    if side.rating.is_some() {
      self.rating = side.rating;
    }
    for (mine, theirs) in [(&mut self.label, side.label), (&mut self.title, side.title), (&mut self.description, side.description), (&mut self.creator_tool, side.creator_tool)] {
      if !theirs.is_empty() {
        *mine = theirs;
      }
    }
    if !side.keywords.is_empty() {
      self.keywords = side.keywords;
    }
    if !side.people.is_empty() {
      self.people = side.people;
    }
    if !side.crs.is_empty() {
      self.crs = side.crs;
      self.curves = side.curves;
    }
    if side.gps.is_some() {
      self.gps = side.gps;
    }
    self.sidecar = side.sidecar;
    self
  }
}

// ---------------------------------------------------------------------------------------------
// Finding the packet

/// The XMP packet inside a picture file, if any.
pub fn embedded(path: &Path) -> Option<String> {
  let file = std::fs::File::open(path).ok()?;
  let mut r = BufReader::with_capacity(64 * 1024, file);
  let head = r.fill_buf().ok()?;
  if head.starts_with(&[0xFF, 0xD8]) {
    return jpeg_packet(&mut r);
  }
  if head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") || head.starts_with(b"IIRO") || head.starts_with(b"IIU\0") {
    if let Some(p) = tiff_packet(&mut r) {
      return Some(p);
    }
  }
  r.seek(SeekFrom::Start(0)).ok()?;
  let mut bytes = Vec::with_capacity(SEARCH_BYTES as usize);
  r.take(SEARCH_BYTES).read_to_end(&mut bytes).ok()?;
  packet_in(&bytes)
}

/// JPEG: walk the segments up to the picture data, reading only their headers, and take the
/// APP1 segment that holds XMP.
fn jpeg_packet<R: Read + Seek>(r: &mut BufReader<R>) -> Option<String> {
  const SIG: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
  r.seek(SeekFrom::Start(2)).ok()?;
  for _ in 0..64 {
    let mut head = [0u8; 4];
    r.read_exact(&mut head).ok()?;
    if head[0] != 0xFF {
      return None;
    }
    let marker = head[1];
    if marker == 0xDA || marker == 0xD9 {
      return None; // picture data: no more metadata
    }
    let len = u16::from_be_bytes([head[2], head[3]]) as usize;
    if len < 2 {
      return None;
    }
    if marker == 0xE1 && len > SIG.len() + 2 {
      let mut body = vec![0u8; len - 2];
      r.read_exact(&mut body).ok()?;
      if body.starts_with(SIG) {
        return Some(String::from_utf8_lossy(&body[SIG.len()..]).into_owned());
      }
    } else {
      r.seek_relative(len as i64 - 2).ok()?;
    }
  }
  None
}

/// TIFF, DNG and most raw files: tag 700 in the first directory.
fn tiff_packet<R: Read + Seek>(r: &mut BufReader<R>) -> Option<String> {
  r.seek(SeekFrom::Start(0)).ok()?;
  let mut head = [0u8; 8];
  r.read_exact(&mut head).ok()?;
  let le = head[0] == b'I';
  let u16_at = |b: &[u8]| if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) };
  let u32_at = |b: &[u8]| if le { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) };
  let ifd = u32_at(&head[4..8]) as u64;
  r.seek(SeekFrom::Start(ifd)).ok()?;
  let mut n = [0u8; 2];
  r.read_exact(&mut n).ok()?;
  let count = u16_at(&n).min(1000) as usize;
  let mut entries = vec![0u8; count * 12];
  r.read_exact(&mut entries).ok()?;
  for e in entries.chunks_exact(12) {
    if u16_at(&e[0..2]) == 700 {
      let len = u32_at(&e[4..8]) as usize;
      if len == 0 || len > MAX_PACKET {
        return None;
      }
      let mut body = vec![0u8; len];
      if len <= 4 {
        body.copy_from_slice(&e[8..8 + len]);
      } else {
        r.seek(SeekFrom::Start(u32_at(&e[8..12]) as u64)).ok()?;
        r.read_exact(&mut body).ok()?;
      }
      return Some(String::from_utf8_lossy(&body).into_owned());
    }
  }
  None
}

/// The `<x:xmpmeta>` element somewhere in a run of bytes.
fn packet_in(bytes: &[u8]) -> Option<String> {
  let find = |needle: &[u8], from: usize| bytes.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|i| i + from);
  let start = find(b"<x:xmpmeta", 0).or_else(|| find(b"<x:xapmeta", 0))?;
  let end = find(b"</x:xmpmeta>", start).map(|i| i + 12).or_else(|| find(b"</x:xapmeta>", start).map(|i| i + 12))?;
  (end - start <= MAX_PACKET).then(|| String::from_utf8_lossy(&bytes[start..end]).into_owned())
}

/// Sidecar names for a picture, most specific first. `IMG_1.xmp` belongs to a JPEG only when no
/// raw file of the same name sits beside it (Lightroom keeps a raw file's settings there).
fn sidecar_names(name: &str, has_raw_twin: bool) -> Vec<String> {
  let stem = Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
  let mut out = vec![format!("{name}.xmp").to_lowercase()];
  if crate::formats::is_raw(name) || !has_raw_twin {
    out.push(format!("{stem}.xmp").to_lowercase());
  }
  out
}

/// The sidecar files in a folder: lower-cased name → real name. Also the stems of its raw files.
pub struct FolderSidecars {
  xmp: HashMap<String, String>,
  raw_stems: HashSet<String>,
}

impl FolderSidecars {
  pub fn list(dir: &Path) -> FolderSidecars {
    let mut xmp = HashMap::new();
    let mut raw_stems = HashSet::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
      for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        if lower.ends_with(".xmp") {
          xmp.insert(lower, name);
        } else if crate::formats::is_raw(&lower) {
          if let Some(s) = Path::new(&lower).file_stem() {
            raw_stems.insert(s.to_string_lossy().into_owned());
          }
        }
      }
    }
    FolderSidecars { xmp, raw_stems }
  }

  fn find(&self, dir: &Path, name: &str) -> Option<PathBuf> {
    if self.xmp.is_empty() {
      return None;
    }
    let stem = Path::new(name).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let twin = !crate::formats::is_raw(name) && self.raw_stems.contains(&stem);
    sidecar_names(name, twin).iter().find_map(|n| self.xmp.get(n)).map(|real| dir.join(real))
  }
}

/// Everything XMP says about a picture, from inside the file and its sidecar. `folder`: the
/// folder's sidecars when already listed (scans), otherwise they're looked up one by one.
pub fn read(path: &Path, folder: Option<&FolderSidecars>) -> Option<Xmp> {
  let name = path.file_name()?.to_string_lossy().into_owned();
  let dir = path.parent()?;
  let inside = embedded(path).and_then(|p| parse(&p)).map(|mut x| {
    x.embedded = true;
    x
  });
  let side_path = match folder {
    Some(f) => f.find(dir, &name),
    None => {
      let listed = FolderSidecars::list(dir);
      listed.find(dir, &name)
    }
  };
  let side = side_path.and_then(|p| {
    let text = std::fs::read(&p).ok().filter(|b| b.len() <= MAX_PACKET)?;
    let mut x = parse(&String::from_utf8_lossy(&text))?;
    x.sidecar = p.file_name().map(|n| n.to_string_lossy().into_owned());
    Some(x)
  });
  match (inside, side) {
    (Some(a), Some(b)) => Some(a.merge(b)),
    (a, b) => a.or(b),
  }
}

// ---------------------------------------------------------------------------------------------
// Parsing

fn short(ns: &str) -> Option<&'static str> {
  Some(match ns {
    "http://purl.org/dc/elements/1.1/" => "dc",
    "http://ns.adobe.com/xap/1.0/" => "xmp",
    "http://ns.adobe.com/camera-raw-settings/1.0/" => "crs",
    "http://ns.adobe.com/lightroom/1.0/" => "lr",
    "http://ns.adobe.com/exif/1.0/" => "exif",
    "http://ns.adobe.com/photoshop/1.0/" => "photoshop",
    "http://www.metadataworkinggroup.com/schemas/regions/" => "mwg-rs",
    "http://ns.microsoft.com/photo/1.0/" => "MicrosoftPhoto",
    "http://ns.microsoft.com/photo/1.2/" => "MP",
    _ => return None,
  })
}

fn is_rdf(n: &roxmltree::Node, name: &str) -> bool {
  n.is_element() && n.tag_name().namespace() == Some(RDF) && n.tag_name().name() == name
}

/// Names on face regions, wherever they sit in the region structure.
fn region_names(node: roxmltree::Node, out: &mut Vec<String>) {
  for d in node.descendants().filter(|n| n.is_element()) {
    for a in d.attributes() {
      if matches!(a.name(), "Name" | "PersonDisplayName") && !a.value().trim().is_empty() {
        out.push(a.value().trim().to_string());
      }
    }
    if matches!(d.tag_name().name(), "Name" | "PersonDisplayName") && !d.children().any(|c| c.is_element()) {
      if let Some(t) = d.text().map(str::trim).filter(|t| !t.is_empty()) {
        out.push(t.to_string());
      }
    }
  }
}

pub fn parse(xml: &str) -> Option<Xmp> {
  let xml = xml.trim_matches(|c: char| c == '\0' || c.is_whitespace());
  let doc = roxmltree::Document::parse(xml).ok()?;
  let rdf = doc.descendants().find(|n| is_rdf(n, "RDF"))?;
  let mut props: HashMap<String, Vec<String>> = HashMap::new();
  let mut people = Vec::new();
  for d in rdf.children().filter(|n| is_rdf(n, "Description")) {
    for a in d.attributes() {
      if let Some(p) = a.namespace().and_then(short) {
        props.insert(format!("{p}:{}", a.name()), vec![a.value().to_string()]);
      }
    }
    for c in d.children().filter(|n| n.is_element()) {
      let Some(p) = c.tag_name().namespace().and_then(short) else { continue };
      let key = format!("{p}:{}", c.tag_name().name());
      if key == "mwg-rs:Regions" || key == "MP:RegionInfo" {
        region_names(c, &mut people);
        continue;
      }
      let list = c.children().find(|n| is_rdf(n, "Bag") || is_rdf(n, "Seq") || is_rdf(n, "Alt"));
      let values: Vec<String> = match list {
        Some(l) => l.children().filter(|n| is_rdf(n, "li")).filter_map(|li| li.text()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(),
        None if !c.children().any(|n| n.is_element()) => c.text().map(|t| vec![t.trim().to_string()]).unwrap_or_default(),
        None => continue,
      };
      props.insert(key, values);
    }
  }

  let one = |k: &str| props.get(k).and_then(|v| v.first()).cloned().unwrap_or_default();
  let mut x = Xmp::default();
  x.rating = one("xmp:Rating").parse::<f64>().ok().map(|r| r.round() as i64).or_else(|| {
    // Windows' percentage: 1, 25, 50, 75, 99.
    one("MicrosoftPhoto:Rating").parse::<f64>().ok().map(|p| if p <= 0.0 { 0 } else { ((p + 24.0) / 25.0).floor().clamp(1.0, 5.0) as i64 })
  });
  x.label = one("xmp:Label");
  x.title = one("dc:title");
  x.description = one("dc:description");
  if x.description.is_empty() {
    x.description = one("photoshop:Headline");
  }
  x.creator_tool = one("xmp:CreatorTool");

  let mut keywords: Vec<String> = props.get("dc:subject").cloned().unwrap_or_default();
  if keywords.is_empty() {
    keywords = props.get("lr:hierarchicalSubject").map(|v| v.iter().filter_map(|h| h.rsplit('|').next().map(str::to_string)).collect()).unwrap_or_default();
  }
  if keywords.is_empty() {
    keywords = props.get("MicrosoftPhoto:LastKeywordXMP").cloned().unwrap_or_default();
  }
  x.keywords = dedupe(keywords.into_iter().map(|k| k.replace(',', " ").trim().to_string()));
  x.people = dedupe(people.into_iter());

  for (k, v) in &props {
    if let Some(name) = k.strip_prefix("crs:") {
      if v.len() == 1 && !name.starts_with("ToneCurve") {
        x.crs.insert(name.to_string(), v[0].clone());
      }
    }
  }
  for (i, key) in ["crs:ToneCurvePV2012", "crs:ToneCurvePV2012Red", "crs:ToneCurvePV2012Green", "crs:ToneCurvePV2012Blue"].iter().enumerate() {
    if let Some(points) = props.get(*key) {
      let pts: Vec<(f64, f64)> = points
        .iter()
        .filter_map(|p| {
          let (a, b) = p.split_once(',')?;
          Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
        })
        .collect();
      let linear = pts.len() == 2 && pts[0] == (0.0, 0.0) && pts[1] == (255.0, 255.0);
      if pts.len() >= 2 && !linear {
        x.curves[i] = pts;
      }
    }
  }
  if let (Some(lat), Some(lon)) = (gps_coord(&one("exif:GPSLatitude")), gps_coord(&one("exif:GPSLongitude"))) {
    x.gps = Some((lat, lon));
  }
  Some(x)
}

fn dedupe(items: impl Iterator<Item = String>) -> Vec<String> {
  let mut seen = HashSet::new();
  items.filter(|s| !s.is_empty() && seen.insert(s.to_lowercase())).collect()
}

/// XMP GPS: "5,24.6201N" or "5,24,37N".
fn gps_coord(s: &str) -> Option<f64> {
  let s = s.trim();
  let hemi = s.chars().last()?;
  let body = &s[..s.len() - hemi.len_utf8()];
  let parts: Vec<f64> = body.split(',').map(|p| p.trim().parse::<f64>()).collect::<Result<_, _>>().ok()?;
  let v = match parts.as_slice() {
    [d, m] => d + m / 60.0,
    [d, m, sec] => d + m / 60.0 + sec / 3600.0,
    _ => return None,
  };
  match hemi.to_ascii_uppercase() {
    'N' | 'E' => Some(v),
    'S' | 'W' => Some(-v),
    _ => None,
  }
}

// ---------------------------------------------------------------------------------------------
// Lightroom develop settings → Picaluma edits

/// The develop settings as Picaluma edits (JSON), for a picture `w`×`h` as stored (before its
/// EXIF orientation). None when there are none, or they're already in the pixels.
pub fn develop_edits(x: &Xmp, w: i64, h: i64, orientation: i64) -> Option<String> {
  if !x.has_develop() || x.already_applied() {
    return None;
  }
  let mut edits: Vec<Value> = Vec::new();
  if x.crs.get("HasCrop").is_some_and(|v| v == "True") && w > 0 && h > 0 {
    let (l, t, r, b) = (x.num("CropLeft"), x.num("CropTop"), x.num("CropRight"), x.num("CropBottom"));
    let angle = x.num("CropAngle");
    if r > l && b > t {
      // Lightroom's crop corners are on the stored picture, the box turned by CropAngle.
      let (sw, sh) = (w as f64, h as f64);
      let th = -angle.to_radians();
      let (dx, dy) = ((r - l) * sw, (b - t) * sh);
      let bw = (dx * th.cos() - dy * th.sin()).abs();
      let bh = (dx * th.sin() + dy * th.cos()).abs();
      let (cu, cv) = ((l + r) / 2.0, (t + b) / 2.0);
      // As the picture is shown (EXIF orientation), which is how Picaluma crops.
      let (ow, oh, ou, ov, obw, obh) = match orientation {
        3 | 4 => (sw, sh, 1.0 - cu, 1.0 - cv, bw, bh),
        5 | 6 => (sh, sw, 1.0 - cv, cu, bh, bw),
        7 | 8 => (sh, sw, cv, 1.0 - cu, bh, bw),
        _ => (sw, sh, cu, cv, bw, bh),
      };
      let deg = -angle;
      // Picaluma's Straighten zooms in until the turned picture fills the crop.
      let a = obw / obh.max(1.0);
      let k = if deg.abs() >= 0.05 {
        let t = deg.abs().to_radians();
        t.cos() + t.sin() * a.max(1.0 / a)
      } else {
        1.0
      };
      let (mut fw, mut fh) = (k * obw / ow, k * obh / oh);
      let over = fw.max(fh);
      if over > 1.0 {
        fw /= over;
        fh /= over;
      }
      let fx = (ou - fw / 2.0).clamp(0.0, 1.0 - fw);
      let fy = (ov - fh / 2.0).clamp(0.0, 1.0 - fh);
      if fw < 0.999 || fh < 0.999 {
        edits.push(json!({ "op": "crop", "r": [round4(fx), round4(fy), round4(fw), round4(fh)] }));
      }
      if deg.abs() >= 0.05 {
        edits.push(json!({ "op": "straighten", "v": (deg.clamp(-45.0, 45.0) * 100.0).round() / 100.0 }));
      }
    }
  }

  let mut lr = serde_json::Map::new();
  let pv2012 = x.crs.contains_key("Exposure2012");
  let map: &[(&str, &str)] = &[
    (if pv2012 { "Exposure2012" } else { "Exposure" }, "exposure"),
    ("Contrast2012", "contrast"),
    ("Highlights2012", "highlights"),
    ("Shadows2012", "shadows"),
    ("Whites2012", "whites"),
    ("Blacks2012", "blacks"),
    ("Texture", "texture"),
    ("Clarity2012", "clarity"),
    ("Dehaze", "dehaze"),
    ("Vibrance", "vibrance"),
    ("Saturation", "saturation"),
    ("IncrementalTemperature", "temp"),
    ("IncrementalTint", "tint"),
    ("ParametricShadows", "pShadows"),
    ("ParametricDarks", "pDarks"),
    ("ParametricLights", "pLights"),
    ("ParametricHighlights", "pHighlights"),
  ];
  for (from, to) in map {
    let v = x.num(from);
    if v != 0.0 {
      lr.insert((*to).into(), json!(v));
    }
  }
  if ["pShadows", "pDarks", "pLights", "pHighlights"].iter().any(|k| lr.contains_key(*k)) {
    for (from, to, def) in [("ParametricShadowSplit", "split1", 25.0), ("ParametricMidtoneSplit", "split2", 50.0), ("ParametricHighlightSplit", "split3", 75.0)] {
      let v = x.crs.get(from).and_then(|v| v.parse::<f64>().ok()).unwrap_or(def);
      lr.insert(to.into(), json!(v));
    }
  }
  let curves: Vec<Vec<f64>> = x.curves.iter().map(|c| c.iter().flat_map(|&(a, b)| [a, b]).collect()).collect();
  let has_curve = curves.iter().any(|c| !c.is_empty());
  if !lr.is_empty() || has_curve {
    let mut e = json!({ "op": "lightroom", "lr": lr });
    if has_curve {
      e["pts"] = json!(curves);
    }
    edits.push(e);
  }
  if x.crs.get("ConvertToGrayscale").is_some_and(|v| v == "True") {
    edits.push(json!({ "op": "bw" }));
  }
  let vignette = x.num("PostCropVignetteAmount");
  if vignette <= -3.0 {
    let mid = x.crs.get("PostCropVignetteMidpoint").and_then(|v| v.parse::<f64>().ok()).unwrap_or(50.0);
    edits.push(json!({ "op": "vignette", "v": round4(((100.0 - mid) / 100.0).clamp(0.0, 1.0)), "a": round4((-vignette / 100.0 * 0.85).min(1.0)) }));
  }
  (!edits.is_empty()).then(|| Value::Array(edits).to_string())
}

fn round4(v: f64) -> f64 {
  (v * 10_000.0).round() / 10_000.0
}

// ---------------------------------------------------------------------------------------------
// Properties

fn signed(v: f64, decimals: usize) -> String {
  let s = format!("{:.*}", decimals, v.abs());
  if v > 0.0 {
    format!("+{s}")
  } else if v < 0.0 {
    format!("−{s}")
  } else {
    s
  }
}

/// Rows for the Properties panel.
pub fn properties(x: &Xmp) -> Vec<(String, String)> {
  let mut rows = Vec::new();
  if let Some(r) = x.rating.filter(|r| *r != 0) {
    let shown = if r < 0 { "Rejected".to_string() } else { format!("{}{}", "★".repeat(r.min(5) as usize), "☆".repeat(5 - r.min(5) as usize)) };
    rows.push(("Rating".into(), shown));
  }
  for (k, v) in [("Label", &x.label), ("Title", &x.title), ("Description", &x.description)] {
    if !v.is_empty() {
      rows.push((k.into(), v.clone()));
    }
  }
  if !x.keywords.is_empty() {
    rows.push(("Keywords".into(), x.keywords.join(", ")));
  }
  if !x.people.is_empty() {
    rows.push(("People".into(), x.people.join(", ")));
  }
  if x.has_develop() {
    let mut parts = Vec::new();
    let pv2012 = x.crs.contains_key("Exposure2012");
    let exposure = x.num(if pv2012 { "Exposure2012" } else { "Exposure" });
    if exposure != 0.0 {
      parts.push(format!("Exposure {}", signed(exposure, 2)));
    }
    for (key, label) in [
      ("Contrast2012", "Contrast"),
      ("Highlights2012", "Highlights"),
      ("Shadows2012", "Shadows"),
      ("Whites2012", "Whites"),
      ("Blacks2012", "Blacks"),
      ("Texture", "Texture"),
      ("Clarity2012", "Clarity"),
      ("Dehaze", "Dehaze"),
      ("Vibrance", "Vibrance"),
      ("Saturation", "Saturation"),
      ("IncrementalTemperature", "Temperature"),
      ("IncrementalTint", "Tint"),
      ("PostCropVignetteAmount", "Vignette"),
      ("GrainAmount", "Grain"),
    ] {
      let v = x.num(key);
      if v != 0.0 {
        parts.push(format!("{label} {}", signed(v, 0)));
      }
    }
    if x.curves.iter().any(|c| !c.is_empty()) {
      parts.push("Tone Curve".into());
    }
    if x.crs.get("ConvertToGrayscale").is_some_and(|v| v == "True") {
      parts.push("Black & White".into());
    }
    if x.crs.get("HasCrop").is_some_and(|v| v == "True") {
      parts.push("Cropped".into());
      let a = x.num("CropAngle");
      if a.abs() >= 0.05 {
        parts.push(format!("Straightened {}°", signed(-a, 1)));
      }
    }
    if let Some(look) = x.crs.get("LookName").filter(|v| !v.is_empty()) {
      parts.push(format!("Look: {look}"));
    }
    let mut text = if parts.is_empty() { "No changes".to_string() } else { parts.join(", ") };
    if x.already_applied() {
      text.push_str(" (already in this picture)");
    }
    rows.push(("Lightroom".into(), text));
  }
  let mut from = Vec::new();
  if x.embedded {
    from.push("in the file".to_string());
  }
  if let Some(s) = &x.sidecar {
    from.push(format!("sidecar {s}"));
  }
  let mut src = from.join(" and ");
  if let Some(first) = src.get(..1) {
    src = first.to_uppercase() + &src[1..];
  }
  if !x.creator_tool.is_empty() {
    src = format!("{src} ({})", x.creator_tool);
  }
  rows.push(("XMP".into(), src));
  rows
}

// ---------------------------------------------------------------------------------------------
// Reading the library

struct Pending {
  id: i64,
  folder_id: i64,
  path: String,
  width: i64,
  height: i64,
  orientation: i64,
}

struct Found {
  id: i64,
  folder_id: i64,
  xmp: Option<Xmp>,
  edits: Option<String>,
}

/// Picture files only (not videos or documents).
fn has_xmp_kind(path: &str) -> bool {
  !crate::formats::is_document_or_movie(path)
}

/// A sidecar changed: its pictures are read again at the next indexing.
pub fn sidecar_changed(db: &Arc<Mutex<Connection>>, sidecar: &Path) {
  let Some(dir) = sidecar.parent() else { return };
  let Some(stem) = sidecar.file_stem().map(|s| s.to_string_lossy().into_owned()) else { return };
  // "IMG_1.CR2.xmp" names its picture; "IMG_1.xmp" any picture called IMG_1.*.
  let exact = dir.join(&stem).to_string_lossy().into_owned();
  let prefix = dir.join(format!("{stem}.")).to_string_lossy().into_owned();
  let conn = db.lock().unwrap();
  let _ = conn.execute(
    "UPDATE photos SET xmp_done = 0 WHERE path = ?1 COLLATE NOCASE OR (substr(path, 1, length(?2)) = ?2 COLLATE NOCASE AND instr(substr(path, length(?2) + 1), '.') = 0)",
    params![exact, prefix],
  );
}

pub fn is_sidecar(path: &Path) -> bool {
  path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xmp"))
}

/// Reads XMP for pictures not read yet (new or changed files, or the whole library once after
/// upgrading), and brings tags, captions, stars, positions and Lightroom edits in.
pub fn read_pending(app: &AppHandle, db: &Arc<Mutex<Connection>>, progress: &mut ScanProgress, folder: Option<i64>) {
  let pending: Vec<Pending> = {
    let conn = db.lock().unwrap();
    let sql = format!(
      "SELECT id, folder_id, path, width, height, orientation FROM photos
       WHERE xmp_done = 0 AND meta_done = 1 AND cloud = 0 {} ORDER BY folder_id",
      if folder.is_some() { "AND folder_id = ?1" } else { "" }
    );
    let Ok(mut stmt) = conn.prepare(&sql) else { return };
    let map = |r: &rusqlite::Row| Ok(Pending { id: r.get(0)?, folder_id: r.get(1)?, path: r.get(2)?, width: r.get(3)?, height: r.get(4)?, orientation: r.get(5)? });
    let rows = match folder {
      Some(f) => stmt.query_map([f], map).map(|r| r.filter_map(Result::ok).collect()),
      None => stmt.query_map([], map).map(|r| r.filter_map(Result::ok).collect()),
    };
    rows.unwrap_or_default()
  };
  if pending.is_empty() {
    return;
  }
  let state = tauri::Manager::state::<crate::AppState>(app);
  let started = Instant::now();
  log::info!("reading XMP of {} pictures", pending.len());
  if folder.is_none() {
    progress.phase = "indexing".into();
    progress.to_index = pending.len() as u64;
    progress.indexed = 0;
    let _ = app.emit("scan-progress", progress.clone());
  }
  let pool = rayon::ThreadPoolBuilder::new().num_threads(4).thread_name(|i| format!("xmp-{i}")).build().unwrap();
  let done = AtomicU64::new(0);
  let mut last_emit = Instant::now();
  let mut found_any = 0usize;
  for batch in pending.chunks(400) {
    if folder.is_none() && state.rescan_requested.load(Ordering::SeqCst) {
      break;
    }
    // Each folder's sidecars listed once.
    let dirs: HashSet<PathBuf> = batch.iter().filter_map(|p| Path::new(&p.path).parent().map(Path::to_path_buf)).collect();
    let listed: HashMap<PathBuf, FolderSidecars> = pool.install(|| dirs.into_par_iter().map(|d| (d.clone(), FolderSidecars::list(&d))).collect());
    let found: Vec<Found> = pool.install(|| {
      batch
        .par_iter()
        .map(|p| {
          let path = Path::new(&p.path);
          let xmp = if has_xmp_kind(&p.path) { read(path, path.parent().and_then(|d| listed.get(d))) } else { None };
          let xmp = xmp.filter(Xmp::meaningful);
          // A picture saved with its edits (File › Save) keeps its original; Lightroom's
          // settings were in that original, and are not applied a second time.
          let edits = xmp
            .as_ref()
            .and_then(|x| develop_edits(x, p.width, p.height, p.orientation))
            .filter(|_| crate::folderini::original_of(path).is_none());
          done.fetch_add(1, Ordering::Relaxed);
          Found { id: p.id, folder_id: p.folder_id, xmp, edits }
        })
        .collect()
    });
    found_any += found.iter().filter(|f| f.xmp.is_some()).count();
    save(db, &found);
    if folder.is_none() {
      progress.indexed = done.load(Ordering::Relaxed);
      progress.current = batch.last().and_then(|p| Path::new(&p.path).parent()?.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
      if last_emit.elapsed() >= Duration::from_millis(750) {
        last_emit = Instant::now();
        let _ = app.emit("scan-progress", progress.clone());
        let _ = app.emit("library-changed", ());
      }
    }
  }
  let _ = app.emit("library-changed", ());
  log::info!("XMP read: {} of {} pictures have some, in {:?}", found_any, pending.len(), started.elapsed());
}

/// Stores what was found, in one transaction. Only fills in: tags are added, a caption, star,
/// position or edits are only set where the picture has none.
fn save(db: &Arc<Mutex<Connection>>, found: &[Found]) {
  let mut conn = db.lock().unwrap();
  let Ok(tx) = conn.transaction() else { return };
  let mut folders = HashSet::new();
  for f in found {
    let _ = tx.execute("UPDATE photos SET xmp_done = 1, xmp = ?1 WHERE id = ?2", params![f.xmp.is_some() as i64, f.id]);
    let Some(x) = &f.xmp else { continue };
    let Ok((tags, caption, starred, edits, has_gps)) = tx.query_row("SELECT tags, caption, starred, edits, has_gps FROM photos WHERE id = ?1", [f.id], |r| {
      Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)? != 0, r.get::<_, String>(3)?, r.get::<_, i64>(4)? != 0))
    }) else {
      continue;
    };
    let mut text_changed = false;
    let mut list: Vec<String> = tags.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
    let before = list.len();
    for k in &x.keywords {
      if !list.iter().any(|t| t.eq_ignore_ascii_case(k)) {
        list.push(k.clone());
      }
    }
    if list.len() != before {
      let _ = tx.execute("UPDATE photos SET tags = ?1 WHERE id = ?2", params![list.join(", "), f.id]);
      text_changed = true;
    }
    let text = if x.description.is_empty() { &x.title } else { &x.description };
    if caption.is_empty() && !text.is_empty() {
      let _ = tx.execute("UPDATE photos SET caption = ?1 WHERE id = ?2", params![text, f.id]);
      text_changed = true;
    }
    if !starred && x.rating.is_some_and(|r| r >= 3) {
      let _ = tx.execute("UPDATE photos SET starred = 1 WHERE id = ?1", [f.id]);
      folders.insert(f.folder_id);
    }
    if !has_gps {
      if let Some((lat, lon)) = x.gps {
        let _ = tx.execute("UPDATE photos SET has_gps = 1, lat = ?1, lon = ?2 WHERE id = ?3", params![lat, lon, f.id]);
      }
    }
    if edits.is_empty() {
      if let Some(e) = &f.edits {
        let _ = tx.execute("UPDATE photos SET edits = ?1 WHERE id = ?2", params![e, f.id]);
      }
    }
    if text_changed {
      let _ = crate::db::reindex_photo(&tx, f.id);
    }
  }
  for f in folders {
    let _ = crate::db::refresh_folder(&tx, f);
  }
  let _ = tx.commit();
}

#[cfg(test)]
mod tests {
  use super::*;

  const SAMPLE: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" xmlns:exif="http://ns.adobe.com/exif/1.0/"
    xmlns:mwg-rs="http://www.metadataworkinggroup.com/schemas/regions/" xmlns:stArea="http://ns.adobe.com/xmp/sType/Area#"
    xmp:Rating="4" xmp:CreatorTool="Adobe Lightroom" crs:HasSettings="True" crs:AlreadyApplied="False"
    crs:Exposure2012="+0.93" crs:Contrast2012="+16" crs:HasCrop="True" crs:CropTop="0.1" crs:CropLeft="0.1"
    crs:CropBottom="0.9" crs:CropRight="0.9" crs:CropAngle="0" crs:ConvertToGrayscale="False"
    exif:GPSLatitude="5,24.6N" exif:GPSLongitude="100,19.8E">
   <dc:subject><rdf:Bag><rdf:li>Penang</rdf:li><rdf:li>Market, night</rdf:li><rdf:li>penang</rdf:li></rdf:Bag></dc:subject>
   <dc:description><rdf:Alt><rdf:li xml:lang="x-default">Opening day</rdf:li></rdf:Alt></dc:description>
   <crs:ToneCurvePV2012><rdf:Seq><rdf:li>0, 0</rdf:li><rdf:li>128, 140</rdf:li><rdf:li>255, 255</rdf:li></rdf:Seq></crs:ToneCurvePV2012>
   <mwg-rs:Regions rdf:parseType="Resource"><mwg-rs:RegionList><rdf:Bag>
     <rdf:li><rdf:Description mwg-rs:Name="Alex" mwg-rs:Type="Face"/></rdf:li>
   </rdf:Bag></mwg-rs:RegionList></mwg-rs:Regions>
  </rdf:Description></rdf:RDF></x:xmpmeta>"#;

  #[test]
  fn reads_lightroom_packet() {
    let x = parse(SAMPLE).unwrap();
    assert_eq!(x.rating, Some(4));
    assert_eq!(x.keywords, vec!["Penang", "Market  night"]);
    assert_eq!(x.description, "Opening day");
    assert_eq!(x.people, vec!["Alex"]);
    assert_eq!(x.curves[0].len(), 3);
    let (lat, lon) = x.gps.unwrap();
    assert!((lat - 5.41).abs() < 1e-6 && (lon - 100.33).abs() < 1e-6);
    assert!(x.meaningful() && x.has_develop() && !x.already_applied());
    let edits: Value = serde_json::from_str(&develop_edits(&x, 6000, 4000, 1).unwrap()).unwrap();
    assert_eq!(edits[0]["op"], "crop");
    assert_eq!(edits[0]["r"], json!([0.1, 0.1, 0.8, 0.8]));
    assert_eq!(edits[1]["op"], "lightroom");
    assert_eq!(edits[1]["lr"]["exposure"], json!(0.93));
    assert_eq!(edits[1]["pts"][0], json!([0.0, 0.0, 128.0, 140.0, 255.0, 255.0]));
  }

  #[test]
  fn applied_settings_are_not_edits() {
    let x = parse(&SAMPLE.replace(r#"crs:AlreadyApplied="False""#, r#"crs:AlreadyApplied="True""#)).unwrap();
    assert!(develop_edits(&x, 6000, 4000, 1).is_none());
  }

  #[test]
  fn turned_crop_matches_lightroom_export() {
    // Measured on a Lightroom export: portrait (orientation 8), crop turned by −2.95°.
    let mut x = Xmp::default();
    for (k, v) in [("HasSettings", "True"), ("HasCrop", "True"), ("CropLeft", "0.07"), ("CropRight", "0.93"), ("CropTop", "0.0"), ("CropBottom", "0.7671"), ("CropAngle", "-2.95")] {
      x.crs.insert(k.into(), v.into());
    }
    let edits: Value = serde_json::from_str(&develop_edits(&x, 6000, 4000, 8).unwrap()).unwrap();
    assert_eq!(edits[1]["v"], json!(2.95));
    let r = &edits[0]["r"];
    // Shown 4000×6000: the box keeps the export's shape after Straighten's zoom.
    let (w, h) = (r[2].as_f64().unwrap() * 4000.0, r[3].as_f64().unwrap() * 6000.0);
    let x0 = (0.86 * 6000.0f64, 0.7671 * 4000.0f64);
    let th = 2.95f64.to_radians();
    let (bw, bh) = (x0.0 * th.cos() - x0.1 * th.sin(), x0.0 * th.sin() + x0.1 * th.cos());
    assert!(((w / h) - (bh / bw)).abs() < 0.01, "{} vs {}", w / h, bh / bw);
  }

  #[test]
  fn jpeg_segment_walk() {
    let packet = format!("http://ns.adobe.com/xap/1.0/\0{SAMPLE}");
    let mut j = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0, 0, 0xFF, 0xE1];
    j.extend_from_slice(&((packet.len() + 2) as u16).to_be_bytes());
    j.extend_from_slice(packet.as_bytes());
    j.extend_from_slice(&[0xFF, 0xDA, 0, 2]);
    let d = std::env::temp_dir().join(format!("picaluma-xmp-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("a.jpg"), &j).unwrap();
    std::fs::write(d.join("a.xmp"), SAMPLE.replace("Opening day", "From the sidecar")).unwrap();
    let x = read(&d.join("a.jpg"), None).unwrap();
    assert!(x.embedded);
    assert_eq!(x.sidecar.as_deref(), Some("a.xmp"));
    assert_eq!(x.description, "From the sidecar");
    // A JPEG beside a raw file of the same name doesn't take the raw file's sidecar.
    std::fs::write(d.join("a.cr2"), b"II*\0\x08\0\0\0\0\0").unwrap();
    let x = read(&d.join("a.jpg"), None).unwrap();
    assert!(x.sidecar.is_none());
    assert_eq!(x.description, "Opening day");
    let _ = std::fs::remove_dir_all(&d);
  }
}

#[cfg(test)]
mod probe {
  /// `XMP_PROBE=<picture> cargo test --lib xmp::probe -- --ignored --nocapture`
  #[test]
  #[ignore]
  fn probe_file() {
    let Ok(p) = std::env::var("XMP_PROBE") else { return };
    for path in p.split(';') {
      let path = std::path::Path::new(path);
      let t = std::time::Instant::now();
      let x = super::read(path, None);
      println!("== {} ({:?})", path.display(), t.elapsed());
      if let Some(x) = x {
        for (k, v) in super::properties(&x) {
          println!("  {k}: {v}");
        }
        let (w, h) = imagesize::size(path).map(|s| (s.width as i64, s.height as i64)).unwrap_or((0, 0));
        let o = std::fs::File::open(path)
          .ok()
          .and_then(|f| exif::Reader::new().read_from_container(&mut std::io::BufReader::new(f)).ok())
          .and_then(|e| e.get_field(exif::Tag::Orientation, exif::In::PRIMARY).and_then(|f| f.value.get_uint(0)))
          .unwrap_or(1) as i64;
        println!("EDITS	{}	{}", path.display(), super::develop_edits(&x, w, h, o).unwrap_or_default());
      }
    }
  }
}
