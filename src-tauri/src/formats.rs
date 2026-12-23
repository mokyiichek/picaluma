//! Which files Picaluma shows, and how each kind is decoded. Like Picasa's Options › File
//! Types, the optional formats can be switched off; unlike Picasa, HEIC/HEIF and AVIF are
//! supported too.

use std::collections::HashSet;
use std::path::Path;
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

/// Always shown (Picasa had no switch for these either).
pub const STANDARD: &[&str] = &["jpg", "jpeg", "jpe", "jfif", "png", "gif", "bmp", "webp", "tif", "tiff"];
pub const HEIF: &[&str] = &["heic", "heif", "hif"];
pub const AVIF: &[&str] = &["avif"];
/// Camera RAW files. Their thumbnails come from the full-size JPEG preview the camera embeds.
pub const RAW: &[&str] = &[
  "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "dng", "orf", "raf", "rw2", "rwl", "pef", "srw", "x3f", "3fr", "erf", "kdc", "mrw", "mos", "iiq",
];
pub const PSD: &[&str] = &["psd"];
pub const TGA: &[&str] = &["tga"];
/// PDF documents: page 1 is the thumbnail; the viewer turns the pages.
pub const PDF: &[&str] = &["pdf"];
/// Word, Excel and PowerPoint (2007 and later), read by Picaluma itself (`office.rs`).
pub const OFFICE: &[&str] = &["docx", "docm", "xlsx", "xlsm", "pptx", "pptm", "ppsx"];
/// MP3 and WAV sound files: a wave icon in the grid, played inside Picaluma (`audio.rs`).
pub const AUDIO: &[&str] = &["mp3", "wav", "wave"];
pub const VIDEO: &[&str] = &["mp4", "m4v", "mov", "qt", "avi", "mkv", "wmv", "asf", "mpg", "mpeg", "m2v", "3gp", "3g2", "mts", "m2ts", "webm", "flv", "mod", "tod"];

/// Options › File Types. Everything is on by default.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct FileTypes {
  pub heif: bool,
  pub avif: bool,
  pub raw: bool,
  pub psd: bool,
  pub tga: bool,
  pub videos: bool,
  pub pdf: bool,
  pub office: bool,
  pub audio: bool,
}

impl Default for FileTypes {
  fn default() -> Self {
    Self { heif: true, avif: true, raw: true, psd: true, tga: true, videos: true, pdf: true, office: true, audio: true }
  }
}

static ENABLED: RwLock<Option<HashSet<&'static str>>> = RwLock::new(None);

/// Sets which extensions the scanner and the live watcher pick up.
pub fn configure(t: &FileTypes) {
  let mut set: HashSet<&'static str> = STANDARD.iter().copied().collect();
  for (on, exts) in [(t.heif, HEIF), (t.avif, AVIF), (t.raw, RAW), (t.psd, PSD), (t.tga, TGA), (t.videos, VIDEO), (t.pdf, PDF), (t.office, OFFICE), (t.audio, AUDIO)] {
    if on {
      set.extend(exts.iter().copied());
    }
  }
  *ENABLED.write().unwrap() = Some(set);
}

fn ext(path: &Path) -> String {
  path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Office's lock files while a document is open ("~$Budget.xls") and dot files such as the
/// "._IMG_1234.jpg" copies macOS leaves on USB drives: never pictures or documents of their own.
pub fn is_temp_file(path: &Path) -> bool {
  path.file_name().map(|n| n.to_string_lossy()).is_some_and(|n| n.starts_with("~$") || n.starts_with('.'))
}

/// A file Picaluma shows with the current File Types settings.
pub fn is_media(path: &Path) -> bool {
  if is_temp_file(path) {
    return false;
  }
  let e = ext(path);
  match &*ENABLED.read().unwrap() {
    Some(set) => set.contains(e.as_str()),
    None => STANDARD.contains(&e.as_str()), // before configure(): the always-on set
  }
}

#[derive(PartialEq, Eq, Debug, Clone, Copy)]
pub enum Kind {
  /// Decoded by Picaluma itself (JPEG, PNG, GIF, BMP, TIFF, WebP, TGA).
  Image,
  /// Camera RAW: the embedded JPEG preview.
  Raw,
  /// Needs the operating system's decoder (HEIC/HEIF, AVIF, PSD).
  System,
  Video,
  /// A PDF document, drawn by Picaluma (`pdf.rs`).
  Pdf,
  /// A Word, Excel or PowerPoint file (`office.rs`).
  Office,
  /// An MP3 or WAV sound file (`audio.rs`).
  Audio,
}

pub fn kind(path: &str) -> Kind {
  let e = ext(Path::new(path));
  let e = e.as_str();
  if VIDEO.contains(&e) {
    Kind::Video
  } else if PDF.contains(&e) {
    Kind::Pdf
  } else if OFFICE.contains(&e) {
    Kind::Office
  } else if AUDIO.contains(&e) {
    Kind::Audio
  } else if RAW.contains(&e) {
    Kind::Raw
  } else if HEIF.contains(&e) || AVIF.contains(&e) || PSD.contains(&e) {
    Kind::System
  } else {
    Kind::Image
  }
}

/// HEIC / HEIF / HIF, decoded by Picaluma itself (`sysimg::system_image` tries that first).
pub fn is_heif(path: &str) -> bool {
  HEIF.contains(&ext(Path::new(path)).as_str())
}

/// Camera raw files (their XMP sidecar is named after them).
pub fn is_raw(path: &str) -> bool {
  RAW.contains(&ext(Path::new(path)).as_str())
}

pub fn is_video(path: &str) -> bool {
  kind(path) == Kind::Video
}

pub fn is_pdf(path: &str) -> bool {
  kind(path) == Kind::Pdf
}

pub fn is_office(path: &str) -> bool {
  kind(path) == Kind::Office
}

pub fn is_audio(path: &str) -> bool {
  kind(path) == Kind::Audio
}

/// Movies, sound files, PDFs and Office files: shown and opened, but not edited, printed or analysed as pictures.
pub fn is_document_or_movie(path: &str) -> bool {
  matches!(kind(path), Kind::Video | Kind::Pdf | Kind::Office | Kind::Audio)
}

/// The largest JPEG embedded in a RAW file (cameras store a full-size preview), found by its
/// start marker and checked by decoding its header. Returns that JPEG's bytes.
pub fn raw_preview(src: &[u8]) -> Option<&[u8]> {
  let mut best: Option<(usize, u64)> = None;
  let mut i = 0;
  while i + 4 < src.len() {
    let Some(pos) = src[i..].windows(3).position(|w| w == [0xFF, 0xD8, 0xFF]) else { break };
    let at = i + pos;
    if let Ok(size) = imagesize::blob_size(&src[at..]) {
      let area = size.width as u64 * size.height as u64;
      if area > 160 * 120 && best.is_none_or(|(_, a)| area > a) {
        best = Some((at, area));
      }
    }
    i = at + 3;
  }
  best.map(|(at, _)| &src[at..])
}

/// An MP4 / MOV / 3GP with sound but no picture (voice recordings, exported music). It gets the
/// wave icon: there is no frame to show, and macOS Quick Look never returns when asked for one.
/// False whenever the file's track list can't be read.
pub fn is_sound_only(path: &str) -> bool {
  matches!(ext(Path::new(path)).as_str(), "mp4" | "m4v" | "mov" | "qt" | "3gp" | "3g2")
    && std::fs::File::open(path).ok().and_then(|mut f| read_moov(&mut f)).is_some_and(|moov| {
      let kinds = track_kinds(&moov);
      kinds.contains(b"soun") && !kinds.contains(b"vide")
    })
}

/// The body of the top-level 'moov' box, found by hopping from box to box (it may be at the end
/// of a file of several GB, so nothing else is read).
pub(crate) fn read_moov(f: &mut (impl std::io::Read + std::io::Seek)) -> Option<Vec<u8>> {
  use std::io::SeekFrom;
  const MAX: u64 = 64 << 20;
  let len = f.seek(SeekFrom::End(0)).ok()?;
  let mut at = 0u64;
  while at + 8 <= len {
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut h = [0u8; 16];
    f.read_exact(&mut h[..8]).ok()?;
    let (mut size, mut head) = (u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64, 8);
    if size == 1 {
      f.read_exact(&mut h[8..]).ok()?;
      size = u64::from_be_bytes(h[8..].try_into().unwrap());
      head = 16;
    } else if size == 0 {
      size = len - at; // to the end of the file
    }
    if size < head {
      return None;
    }
    if &h[4..8] == b"moov" {
      let n = size - head;
      if n > MAX || at + size > len {
        return None;
      }
      let mut body = vec![0; n as usize];
      f.read_exact(&mut body).ok()?;
      return Some(body);
    }
    at = at.checked_add(size)?;
  }
  None
}

/// The boxes inside a box: (type, body).
pub(crate) fn boxes(mut b: &[u8]) -> Vec<(&[u8], &[u8])> {
  let mut out = Vec::new();
  while b.len() >= 8 {
    let size = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
    if size < 8 || size > b.len() {
      break;
    }
    out.push((&b[4..8], &b[8..size]));
    b = &b[size..];
  }
  out
}

/// Each track's media type ("vide", "soun", "tmcd"…), from moov › trak › mdia › hdlr.
fn track_kinds(moov: &[u8]) -> Vec<[u8; 4]> {
  let inside = |b, name: &'static [u8]| boxes(b).into_iter().filter(move |(t, _)| *t == name).map(|(_, body)| body);
  inside(moov, b"trak")
    .flat_map(|t| inside(t, b"mdia"))
    .flat_map(|m| inside(m, b"hdlr"))
    .filter_map(|h| h.get(8..12)?.try_into().ok())
    .collect()
}

/// Creation time and frame size from an MP4 / MOV / 3GP header ('mvhd' and 'tkhd' boxes).
/// Returns (naive-local-free UTC seconds, width, height).
pub fn video_info(head: &[u8]) -> (Option<i64>, i64, i64) {
  const MAC_EPOCH: i64 = 2_082_844_800; // seconds from 1904-01-01 to 1970-01-01
  let find = |tag: &[u8], from: usize| head[from.min(head.len())..].windows(4).position(|w| w == tag).map(|p| p + from);
  let be32 = |at: usize| head.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as u64);
  let be64 = |at: usize| head.get(at..at + 8).map(|b| u64::from_be_bytes(b.try_into().unwrap()));
  let mut taken = None;
  if let Some(p) = find(b"mvhd", 0) {
    let version = head.get(p + 4).copied().unwrap_or(0);
    let t = if version == 1 { be64(p + 8) } else { be32(p + 8) };
    if let Some(t) = t.filter(|&t| t as i64 > MAC_EPOCH) {
      taken = Some(t as i64 - MAC_EPOCH);
    }
  }
  // The first track header with a frame size is the video track (audio tracks have 0 x 0).
  let (mut w, mut h) = (0, 0);
  let mut from = 0;
  while let Some(p) = find(b"tkhd", from) {
    let version = head.get(p + 4).copied().unwrap_or(0);
    let dims = if version == 1 { p + 4 + 88 } else { p + 4 + 76 };
    if let (Some(fw), Some(fh)) = (be32(dims), be32(dims + 4)) {
      if fw > 0 && fh > 0 {
        w = (fw >> 16) as i64;
        h = (fh >> 16) as i64;
        break;
      }
    }
    from = p + 4;
  }
  (taken, w, h)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn file_types_switch_formats_on_and_off() {
    configure(&FileTypes::default());
    for f in ["a.JPG", "b.heic", "c.CR2", "d.nef", "e.dng", "f.psd", "g.tga", "h.mp4", "i.MOV", "j.avif", "k.mkv"] {
      assert!(is_media(Path::new(f)), "{f}");
    }
    assert!(!is_media(Path::new("notes.txt")) && !is_media(Path::new("x.jpg.crdownload")));
    configure(&FileTypes { raw: false, videos: false, ..FileTypes::default() });
    assert!(!is_media(Path::new("c.CR2")) && !is_media(Path::new("h.mp4")));
    assert!(is_media(Path::new("a.jpg")) && is_media(Path::new("b.heic")));
    configure(&FileTypes::default());
    assert_eq!(kind("x/IMG.CR3"), Kind::Raw);
    assert_eq!(kind("x/IMG.HEIC"), Kind::System);
    assert_eq!(kind("x/clip.mov"), Kind::Video);
    assert_eq!(kind("x/a.tga"), Kind::Image);
    assert_eq!(kind("x/Report.PDF"), Kind::Pdf);
    assert!(is_media(Path::new("doc.pdf")));
    configure(&FileTypes { pdf: false, ..FileTypes::default() });
    assert!(!is_media(Path::new("doc.pdf")));
    assert_eq!(kind("x/Plan.DOCX"), Kind::Office);
    assert!(is_media(Path::new("b.xlsx")));
    assert!(!is_media(Path::new("~$有你市集27.0 final .xlsx")) && !is_media(Path::new("._IMG_1.jpg")));
    configure(&FileTypes { office: false, ..FileTypes::default() });
    assert!(!is_media(Path::new("b.xlsx")) && !is_media(Path::new("c.pptx")));
    configure(&FileTypes::default());
    assert!(is_media(Path::new("song.MP3")) && is_media(Path::new("take 1.wav")));
    assert_eq!(kind("x/song.mp3"), Kind::Audio);
    assert!(is_document_or_movie("x/take.WAV"));
    configure(&FileTypes { audio: false, ..FileTypes::default() });
    assert!(!is_media(Path::new("song.mp3")) && !is_media(Path::new("take.wav")));
    configure(&FileTypes::default());
  }

  #[test]
  fn finds_the_largest_embedded_jpeg() {
    let jpeg = |w: u32, h: u32| {
      let img = image::RgbImage::new(w, h);
      let mut out = Vec::new();
      image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 70).encode_image(&img).unwrap();
      out
    };
    // A fake RAW: header bytes, a small thumbnail, sensor data, then the big preview.
    let mut raw = b"II*\0fake raw header".to_vec();
    raw.extend(jpeg(160, 120));
    raw.extend(vec![0x55; 5000]);
    let big = jpeg(1200, 800);
    raw.extend(&big);
    let preview = raw_preview(&raw).expect("preview found");
    let size = imagesize::blob_size(preview).unwrap();
    assert_eq!((size.width, size.height), (1200, 800));
  }

  #[test]
  fn tells_sound_only_mp4_from_a_movie() {
    let bx = |t: &[u8], body: &[u8]| [&((body.len() + 8) as u32).to_be_bytes()[..], t, body].concat();
    let trak = |kind: &[u8]| bx(b"trak", &bx(b"mdia", &bx(b"hdlr", &[&[0u8; 8][..], kind, &[0u8; 12][..]].concat())));
    let check = |name: &str, bytes: &[u8]| {
      let p = std::env::temp_dir().join(format!("picaluma-sound-{}-{name}", std::process::id()));
      std::fs::write(&p, bytes).unwrap();
      let r = is_sound_only(&p.to_string_lossy());
      std::fs::remove_file(&p).ok();
      r
    };
    let head = [bx(b"ftyp", b"isom"), bx(b"mdat", &[7; 5000])].concat();
    let sound = [head.clone(), bx(b"moov", &trak(b"soun"))].concat();
    let movie = [head.clone(), bx(b"moov", &[trak(b"soun"), trak(b"vide")].concat())].concat();
    assert!(check("a.mp4", &sound) && check("b.MOV", &sound));
    assert!(!check("c.mp4", &movie));
    // Cut short, no track list, not an MP4 at all, or another container: left to the system.
    assert!(!check("d.mp4", &sound[..sound.len() - 6]) && !check("e.mp4", &head) && !check("f.mp4", b"nonsense, really"));
    assert!(!check("g.avi", &sound));
  }

  #[test]
  fn reads_mp4_creation_time_and_size() {
    // Minimal 'mvhd' (version 0, created 2020-01-01) and a video 'tkhd' of 1920 x 1080.
    let created: u32 = (1_577_836_800i64 + 2_082_844_800) as u32;
    let mut head = b"....ftypisom....moov....mvhd".to_vec();
    head.extend([0, 0, 0, 0]); // version + flags
    head.extend(created.to_be_bytes());
    head.extend(vec![0; 80]);
    head.extend(b"....tkhd");
    head.extend([0, 0, 0, 7]);
    head.extend(vec![0; 72]);
    head.extend((1920u32 << 16).to_be_bytes());
    head.extend((1080u32 << 16).to_be_bytes());
    let (taken, w, h) = video_info(&head);
    assert_eq!(taken, Some(1_577_836_800));
    assert_eq!((w, h), (1920, 1080));
  }
}
