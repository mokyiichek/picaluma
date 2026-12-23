//! MP3 and WAV sound files: a wave icon for the thumbnail, and the details Properties shows
//! (length, title, artist, sample rate…) read from the file's own headers. Playing is done by
//! the UI's audio player, streamed over `photo://` like a movie.

use std::io::{Read, Seek, SeekFrom};

use image::{imageops, Rgb, RgbImage};

/// The icon's size (4:3, like a picture), so the grid lays sound files out like photos.
pub const ICON_W: u32 = 480;
pub const ICON_H: u32 = 360;

/// 0 for MP3, 1 for WAV (the grid's badge and colour).
pub fn audio_kind(path: &str) -> Option<u8> {
  match path.rsplit('.').next().map(|e| e.to_lowercase()).as_deref() {
    Some("mp3") => Some(0),
    Some("wav") | Some("wave") => Some(1),
    _ => None,
  }
}

/// The badge and colour of a movie file that has only sound: 2 for MP4 and the like, 3 for MOV.
pub fn sound_only_kind(name: &str) -> u8 {
  match name.rsplit('.').next().map(|e| e.to_lowercase()).as_deref() {
    Some("mov") | Some("qt") => 3,
    _ => 2,
  }
}

/// The thumbnail: a coloured tile with a white sound wave. MP3 is violet, WAV is teal, and an
/// MP4 or MOV that has only sound is orange. Drawn
/// twice as big and scaled down, so the bars' round ends are smooth.
pub fn icon(path: &str) -> RgbImage {
  const S: u32 = 2;
  let (w, h) = (ICON_W * S, ICON_H * S);
  let (top, bottom): ([f32; 3], [f32; 3]) = match audio_kind(path) {
    Some(1) => ([22.0, 170.0, 130.0], [18.0, 120.0, 178.0]),
    Some(_) => ([92.0, 108.0, 242.0], [128.0, 72.0, 222.0]),
    None => ([246.0, 158.0, 58.0], [222.0, 82.0, 74.0]),
  };
  let mut img = RgbImage::from_fn(w, h, |_, y| {
    let t = y as f32 / (h - 1) as f32;
    Rgb([0, 1, 2].map(|i| (top[i] + (bottom[i] - top[i]) * t).round() as u8))
  });

  // The wave: bars about the middle line, tallest in the centre, with an uneven rhythm.
  const BARS: usize = 29;
  let span = w as f32 * 0.72;
  let step = span / BARS as f32;
  let r = step * 0.28; // bar half-width (and its round ends' radius)
  let x0 = (w as f32 - span) / 2.0 + step / 2.0;
  let yc = h as f32 / 2.0;
  let c = (BARS - 1) as f32 / 2.0;
  for i in 0..BARS {
    let f = i as f32;
    let bell = (-((f - c) / (BARS as f32 * 0.34)).powi(2)).exp();
    let rhythm = ((f * 0.9).sin() * 0.55 + (f * 2.3 + 1.0).sin() * 0.45).abs();
    let half = (h as f32 * 0.34) * (0.12 + 0.88 * bell * (0.35 + 0.65 * rhythm));
    capsule(&mut img, x0 + f * step, yc - half, yc + half, r);
  }
  imageops::resize(&img, ICON_W, ICON_H, imageops::FilterType::Triangle)
}

/// A white upright bar with round ends from y1 to y2, blended over the tile.
fn capsule(img: &mut RgbImage, cx: f32, y1: f32, y2: f32, r: f32) {
  let (w, h) = img.dimensions();
  let (xa, xb) = ((cx - r - 1.0).max(0.0) as u32, ((cx + r + 1.0) as u32).min(w - 1));
  let (ya, yb) = ((y1 - r - 1.0).max(0.0) as u32, ((y2 + r + 1.0) as u32).min(h - 1));
  for y in ya..=yb {
    for x in xa..=xb {
      let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
      let dy = if py < y1 { y1 - py } else if py > y2 { py - y2 } else { 0.0 };
      let d = ((px - cx).powi(2) + dy * dy).sqrt();
      let a = (r + 0.5 - d).clamp(0.0, 1.0) * 0.96;
      if a > 0.0 {
        let p = img.get_pixel_mut(x, y);
        for ch in 0..3 {
          p[ch] = (p[ch] as f32 * (1.0 - a) + 255.0 * a).round() as u8;
        }
      }
    }
  }
}

/// What Properties lists for a sound file.
pub fn properties(path: &str) -> Vec<(String, String)> {
  let info = match audio_kind(path) {
    Some(1) => read_head(path, 1 << 16).and_then(|b| wav_info(&b)),
    Some(_) => mp3_info(path),
    None => mp4_info(path),
  };
  let Some(i) = info else { return Vec::new() };
  let mut rows = Vec::new();
  let mut add = |k: &str, v: String| {
    if !v.is_empty() {
      rows.push((k.to_string(), v));
    }
  };
  add("Title", i.title);
  add("Artist", i.artist);
  add("Album", i.album);
  add("Year", i.year);
  if let Some(s) = i.seconds {
    add("Length", fmt_length(s));
  }
  if i.kbps > 0 {
    add("Bit Rate", format!("{} kbps{}", i.kbps, if i.vbr { " (variable)" } else { "" }));
  }
  if i.sample_rate > 0 {
    add("Sample Rate", format!("{} kHz", trim_khz(i.sample_rate)));
  }
  if i.bits > 0 {
    add("Bits per Sample", i.bits.to_string());
  }
  add(
    "Channels",
    match i.channels {
      0 => String::new(),
      1 => "Mono".into(),
      2 => "Stereo".into(),
      n => n.to_string(),
    },
  );
  rows
}

#[derive(Default, Debug)]
struct Info {
  title: String,
  artist: String,
  album: String,
  year: String,
  seconds: Option<f64>,
  kbps: u32,
  vbr: bool,
  sample_rate: u32,
  channels: u16,
  bits: u16,
}

fn read_head(path: &str, n: u64) -> Option<Vec<u8>> {
  let mut b = Vec::new();
  std::fs::File::open(path).ok()?.take(n).read_to_end(&mut b).ok()?;
  Some(b)
}

fn fmt_length(s: f64) -> String {
  let t = s.round() as u64;
  if t >= 3600 {
    format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
  } else {
    format!("{}:{:02}", t / 60, t % 60)
  }
}

fn trim_khz(hz: u32) -> String {
  // 44.1, 22.05, 48
  let k = format!("{:.2}", hz as f64 / 1000.0);
  k.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn le16(b: &[u8], at: usize) -> Option<u16> {
  b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}
fn le32(b: &[u8], at: usize) -> Option<u32> {
  b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
fn be32(b: &[u8], at: usize) -> Option<u32> {
  b.get(at..at + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

/// RIFF/WAVE: the "fmt " chunk (channels, rate, bits) and the "data" chunk's size (the length).
fn wav_info(b: &[u8]) -> Option<Info> {
  if b.get(0..4)? != b"RIFF" || b.get(8..12)? != b"WAVE" {
    return None;
  }
  let mut i = Info::default();
  let mut byte_rate = 0u32;
  let mut at = 12;
  while at + 8 <= b.len() {
    let id = &b[at..at + 4];
    let size = le32(b, at + 4)? as usize;
    let body = at + 8;
    match id {
      b"fmt " => {
        i.channels = le16(b, body + 2)?;
        i.sample_rate = le32(b, body + 4)?;
        byte_rate = le32(b, body + 8)?;
        i.bits = le16(b, body + 14)?;
        i.kbps = byte_rate * 8 / 1000;
      }
      b"data" => {
        if byte_rate > 0 {
          i.seconds = Some(size as f64 / byte_rate as f64);
        }
        break;
      }
      _ => {}
    }
    at = body + size + (size & 1);
  }
  (i.sample_rate > 0).then_some(i)
}

/// An MP4 / MOV with only sound: the length ('mvhd') and the sound track's format ('stsd').
fn mp4_info(path: &str) -> Option<Info> {
  use crate::formats::boxes;
  let mut f = std::fs::File::open(path).ok()?;
  let len = f.metadata().ok()?.len();
  let moov = crate::formats::read_moov(&mut f)?;
  let mut i = Info::default();
  let find = |b, path: &[&[u8]]| path.iter().try_fold(b, |b, name| boxes(b).into_iter().find(|(t, _)| t == name).map(|(_, body)| body));
  if let Some(h) = find(&moov, &[b"mvhd"]) {
    let (scale, ticks) = if h.first() == Some(&1) {
      (be32(h, 20)?, ((be32(h, 24)? as u64) << 32) | be32(h, 28)? as u64)
    } else {
      (be32(h, 12)?, be32(h, 16)? as u64)
    };
    if scale > 0 && ticks > 0 {
      let secs = ticks as f64 / scale as f64;
      i.seconds = Some(secs);
      i.kbps = (len as f64 * 8.0 / secs / 1000.0).round() as u32;
    }
  }
  // The first sound track's sample entry: channels, and the rate as 16.16 fixed point.
  let sound = boxes(&moov).into_iter().filter(|(t, _)| t == b"trak").find_map(|(_, t)| {
    let is_sound = find(t, &[b"mdia", b"hdlr"])?.get(8..12)? == b"soun";
    is_sound.then(|| find(t, &[b"mdia", b"minf", b"stbl", b"stsd"])).flatten()
  });
  if let Some(e) = sound.and_then(|s| s.get(8..)) {
    if e.get(16..18) == Some(&[0, 2]) {
      // QuickTime's version 2 entry has its own fields: the rate as a 64-bit float, then channels.
      i.sample_rate = e.get(40..48).map_or(0, |b| f64::from_be_bytes(b.try_into().unwrap()) as u32);
      i.channels = be32(e, 48).unwrap_or(0) as u16;
    } else {
      i.channels = e.get(24..26).map_or(0, |c| u16::from_be_bytes([c[0], c[1]]));
      i.sample_rate = be32(e, 32).unwrap_or(0) >> 16;
    }
  }
  Some(i)
}

/// MP3: the ID3v2 tag (title, artist, album, year), then the first audio frame's header, and
/// its Xing/Info header when the file has one (variable bit rate: the exact frame count).
fn mp3_info(path: &str) -> Option<Info> {
  let mut f = std::fs::File::open(path).ok()?;
  let len = f.metadata().ok()?.len();
  let mut head = [0u8; 10];
  f.read_exact(&mut head).ok()?;
  let mut i = Info::default();
  let mut audio_start = 0u64;
  if &head[0..3] == b"ID3" {
    let size = syncsafe(&head[6..10]) as u64;
    let footer = if head[5] & 0x10 != 0 { 10 } else { 0 };
    audio_start = 10 + size + footer;
    // Text frames come before the cover picture; the first 256 KB is plenty for them.
    let mut tag = Vec::new();
    (&mut f).take(size.min(256 << 10)).read_to_end(&mut tag).ok()?;
    read_id3(&tag, head[3], &mut i);
  }
  f.seek(SeekFrom::Start(audio_start)).ok()?;
  let mut b = Vec::new();
  (&mut f).take(64 << 10).read_to_end(&mut b).ok()?;
  let (at, fr) = (0..b.len().saturating_sub(4)).find_map(|p| frame_header(&b[p..]).map(|h| (p, h)))?;
  i.sample_rate = fr.rate;
  i.channels = if fr.mono { 1 } else { 2 };
  i.kbps = fr.kbps;
  let side = match (fr.mpeg1, fr.mono) {
    (true, false) => 32,
    (true, true) => 17,
    (false, false) => 17,
    (false, true) => 9,
  };
  let x = at + 4 + side;
  let frames = match b.get(x..x + 4) {
    Some(t) if t == b"Xing" || t == b"Info" => be32(&b, x + 4).filter(|fl| fl & 1 != 0).and_then(|_| be32(&b, x + 8)),
    _ => None,
  };
  let audio_bytes = len.saturating_sub(audio_start + at as u64);
  match frames {
    Some(n) if n > 0 => {
      let secs = n as f64 * fr.samples as f64 / fr.rate as f64;
      i.seconds = Some(secs);
      i.vbr = &b[x..x + 4] == b"Xing";
      if i.vbr && secs > 0.0 {
        i.kbps = (audio_bytes as f64 * 8.0 / secs / 1000.0).round() as u32;
      }
    }
    _ if fr.kbps > 0 => i.seconds = Some(audio_bytes as f64 * 8.0 / (fr.kbps as f64 * 1000.0)),
    _ => {}
  }
  Some(i)
}

fn syncsafe(b: &[u8]) -> u32 {
  b.iter().fold(0, |acc, &x| (acc << 7) | (x & 0x7F) as u32)
}

/// Text frames of an ID3v2.3 / 2.4 tag.
fn read_id3(tag: &[u8], version: u8, i: &mut Info) {
  if version < 3 {
    return;
  }
  let mut at = 0;
  while at + 10 <= tag.len() {
    let id = &tag[at..at + 4];
    if id[0] == 0 {
      break; // padding
    }
    let size = if version >= 4 { syncsafe(&tag[at + 4..at + 8]) } else { be32(tag, at + 4).unwrap_or(0) } as usize;
    let body = at + 10;
    let Some(data) = tag.get(body..body + size) else { break };
    let slot = match id {
      b"TIT2" => Some(&mut i.title),
      b"TPE1" => Some(&mut i.artist),
      b"TALB" => Some(&mut i.album),
      b"TYER" | b"TDRC" => Some(&mut i.year),
      _ => None,
    };
    if let Some(slot) = slot {
      *slot = id3_text(data);
    }
    at = body + size;
  }
}

fn id3_text(d: &[u8]) -> String {
  let Some((&enc, rest)) = d.split_first() else { return String::new() };
  let s = match enc {
    1 | 2 => {
      let (be, body) = match rest {
        [0xFE, 0xFF, r @ ..] => (true, r),
        [0xFF, 0xFE, r @ ..] => (false, r),
        r => (enc == 2, r),
      };
      let units: Vec<u16> = body.chunks_exact(2).map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect();
      String::from_utf16_lossy(&units)
    }
    3 => String::from_utf8_lossy(rest).into_owned(),
    _ => rest.iter().map(|&c| c as char).collect(),
  };
  s.trim_matches(|c: char| c == '\0' || c.is_whitespace()).replace('\0', " / ")
}

struct Frame {
  mpeg1: bool,
  mono: bool,
  kbps: u32,
  rate: u32,
  samples: u32,
}

/// An MPEG audio Layer III frame header (11 sync bits, then version, layer, bit rate, rate).
fn frame_header(b: &[u8]) -> Option<Frame> {
  if b.len() < 4 || b[0] != 0xFF || b[1] & 0xE0 != 0xE0 {
    return None;
  }
  let version = (b[1] >> 3) & 3; // 0 = 2.5, 2 = 2, 3 = 1
  let layer = (b[1] >> 1) & 3; // 1 = Layer III
  let bi = (b[2] >> 4) as usize;
  let ri = ((b[2] >> 2) & 3) as usize;
  if version == 1 || layer != 1 || bi == 0 || bi == 15 || ri == 3 {
    return None;
  }
  const V1: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
  const V2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
  let mpeg1 = version == 3;
  let base = [44100, 48000, 32000][ri];
  let rate = match version {
    3 => base,
    2 => base / 2,
    _ => base / 4,
  };
  Some(Frame { mpeg1, mono: b[3] >> 6 == 3, kbps: if mpeg1 { V1[bi] } else { V2[bi] }, rate, samples: if mpeg1 { 1152 } else { 576 } })
}

#[cfg(test)]
mod tests {
  use super::*;

  fn tmp(name: &str, bytes: &[u8]) -> String {
    let p = std::env::temp_dir().join(format!("picaluma-audio-test-{}-{name}", std::process::id()));
    std::fs::write(&p, bytes).unwrap();
    p.to_string_lossy().into_owned()
  }

  #[test]
  fn reads_wav_details() {
    // 2 seconds of 16-bit stereo at 44.1 kHz.
    let data_len: u32 = 44_100 * 2 * 2 * 2;
    let mut w = b"RIFF".to_vec();
    w.extend((36 + data_len).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend(1u16.to_le_bytes()); // PCM
    w.extend(2u16.to_le_bytes());
    w.extend(44_100u32.to_le_bytes());
    w.extend((44_100u32 * 4).to_le_bytes());
    w.extend(4u16.to_le_bytes());
    w.extend(16u16.to_le_bytes());
    w.extend(b"data");
    w.extend(data_len.to_le_bytes());
    w.extend(vec![0u8; 1000]);
    let p = tmp("a.wav", &w);
    let rows = properties(&p);
    let get = |k: &str| rows.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
    assert_eq!(get("Length").as_deref(), Some("0:02"));
    assert_eq!(get("Sample Rate").as_deref(), Some("44.1 kHz"));
    assert_eq!(get("Channels").as_deref(), Some("Stereo"));
    assert_eq!(get("Bits per Sample").as_deref(), Some("16"));
    std::fs::remove_file(p).ok();
  }

  #[test]
  fn reads_mp3_tag_and_length() {
    // ID3v2.3 with a title and an artist, then 128 kbps MPEG-1 stereo frames for ~10 s.
    let frame = |id: &[u8], text: &str| {
      let mut f = id.to_vec();
      f.extend(((text.len() + 1) as u32).to_be_bytes());
      f.extend([0, 0, 3]);
      f.extend(text.as_bytes());
      f
    };
    let mut body = frame(b"TIT2", "Morning Song");
    body.extend(frame(b"TPE1", "Someone"));
    body.extend(vec![0u8; 20]); // padding
    let n = body.len() as u32;
    let mut m = b"ID3\x03\x00\x00".to_vec();
    m.extend([(n >> 21) & 0x7F, (n >> 14) & 0x7F, (n >> 7) & 0x7F, n & 0x7F].map(|x| x as u8));
    m.extend(body);
    let audio = 128_000 / 8 * 10; // 10 seconds at 128 kbps
    let mut frames = vec![0u8; audio];
    for c in frames.chunks_mut(417) {
      if c.len() >= 4 {
        c[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
      }
    }
    m.extend(frames);
    let p = tmp("b.mp3", &m);
    let rows = properties(&p);
    let get = |k: &str| rows.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
    assert_eq!(get("Title").as_deref(), Some("Morning Song"));
    assert_eq!(get("Artist").as_deref(), Some("Someone"));
    assert_eq!(get("Length").as_deref(), Some("0:10"));
    assert_eq!(get("Bit Rate").as_deref(), Some("128 kbps"));
    assert_eq!(get("Sample Rate").as_deref(), Some("44.1 kHz"));
    std::fs::remove_file(p).ok();
  }

  #[test]
  fn reads_the_sound_track_of_an_mp4_or_mov() {
    let bx = |t: &[u8], body: &[u8]| [&((body.len() + 8) as u32).to_be_bytes()[..], t, body].concat();
    let file = |entry: &[u8]| {
      let mut mvhd = vec![0u8; 100];
      mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
      mvhd[16..20].copy_from_slice(&84_000u32.to_be_bytes());
      let hdlr = [&[0u8; 8][..], b"soun", &[0u8; 12]].concat();
      let stsd = bx(b"stsd", &[&[0, 0, 0, 0, 0, 0, 0, 1][..], &bx(b"mp4a", entry)].concat());
      let mdia = [bx(b"hdlr", &hdlr), bx(b"minf", &bx(b"stbl", &stsd))].concat();
      bx(b"moov", &[bx(b"mvhd", &mvhd), bx(b"trak", &bx(b"mdia", &mdia))].concat())
    };
    // Offsets are 8 less than in the entry, whose size and type `bx` adds.
    let mut v0 = vec![0u8; 28];
    v0[16..18].copy_from_slice(&2u16.to_be_bytes());
    v0[24..28].copy_from_slice(&(44_100u32 << 16).to_be_bytes());
    let mut v2 = vec![0u8; 64];
    v2[8..10].copy_from_slice(&2u16.to_be_bytes());
    v2[16..18].copy_from_slice(&3u16.to_be_bytes());
    v2[32..40].copy_from_slice(&48_000f64.to_be_bytes());
    v2[40..44].copy_from_slice(&1u32.to_be_bytes());
    for (name, entry, rate, channels) in [("v.mp4", v0, "44.1 kHz", "Stereo"), ("v.mov", v2, "48 kHz", "Mono")] {
      let p = tmp(name, &file(&entry));
      let rows = properties(&p);
      let get = |k: &str| rows.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
      assert_eq!((get("Length"), get("Sample Rate"), get("Channels")), (Some("1:24"), Some(rate), Some(channels)));
      std::fs::remove_file(p).ok();
    }
  }

  #[test]
  fn draws_the_wave_icon() {
    let img = icon("x/song.mp3");
    assert_eq!(img.dimensions(), (ICON_W, ICON_H));
    // The middle of the wave is white; the corner is the tile colour.
    let mid = img.get_pixel(ICON_W / 2, ICON_H / 2);
    assert!(mid.0.iter().all(|&c| c > 230), "{mid:?}");
    assert!(img.get_pixel(4, 4).0[2] > 200 && img.get_pixel(4, 4).0[1] < 150);
    assert_ne!(icon("x/a.wav").get_pixel(4, 4), img.get_pixel(4, 4));
    let mp4 = icon("x/voice.mp4");
    assert!(mp4.get_pixel(4, 4).0[0] > 230 && mp4.get_pixel(4, 4).0[2] < 90);
    assert_eq!((sound_only_kind("a.MP4"), sound_only_kind("b.mov")), (2, 3));
    assert_eq!(audio_kind("A.WAV"), Some(1));
    assert_eq!(audio_kind("b.Mp3"), Some(0));
  }
}
