//! Pictures from the operating system's own decoders, for formats Picaluma doesn't decode itself:
//! HEIC/HEIF, AVIF and PSD, RAW files without a usable preview, and video frames.
//!
//! - Windows: the Shell thumbnail engine Explorer uses (IShellItemImageFactory), so whatever
//!   codecs the PC has (HEIF/AV1/Raw Image Extensions, video codecs) just work.
//! - macOS: `sips` (ImageIO) for pictures and Quick Look (`qlmanage`) for video frames.
//! - Linux: `ffmpeg` for video frames when it's installed.
//!
//! Results come back upright (orientation already applied).

use image::DynamicImage;

/// A still picture decoded by the system, at most `edge` pixels on its longest side. HEIC/HEIF
/// is decoded by Picaluma itself first, so it works without the system's HEIF codec.
pub fn system_image(path: &str, edge: u32) -> Result<DynamicImage, String> {
  if crate::formats::is_heif(path) {
    match heif(path, edge) {
      Ok(img) => return Ok(img),
      Err(e) => log::info!("built-in HEIF decoder: {e}; trying the system's ({path})"),
    }
  }
  imp::image(path, edge)
}

/// HEIC/HEIF with the pure-Rust decoder: upright (irot/imir applied), display-ready sRGB.
fn heif(path: &str, edge: u32) -> Result<DynamicImage, String> {
  // One at a time: each decode already spreads its tiles over every core, and several at once
  // would keep the CPU flat out (this PC shuts down on long full-load heat).
  static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
  let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
  let d = heif_oxide::decode_file(path).map_err(|e| e.to_string())?;
  let (w, h) = (d.width, d.height);
  let img = match d.pixels {
    heif_oxide::Pixels::Rgb8(ref v) => DynamicImage::ImageRgb8(image::RgbImage::from_raw(w, h, v.clone()).ok_or("bad HEIF size")?),
    _ => DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, d.to_rgba8()).ok_or("bad HEIF size")?),
  };
  Ok(if w.max(h) > edge { img.resize(edge, edge, image::imageops::FilterType::Triangle) } else { img })
}

/// A representative frame of a video, at most `edge` pixels on its longest side.
pub fn video_frame(path: &str, edge: u32) -> Result<DynamicImage, String> {
  imp::video(path, edge)
}

#[cfg(windows)]
mod imp {
  use image::{DynamicImage, RgbImage};
  use windows::core::PCWSTR;
  use windows::Win32::Foundation::SIZE;
  use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
  };
  use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
  use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY};

  pub fn image(path: &str, edge: u32) -> Result<DynamicImage, String> {
    shell(path, edge)
  }

  pub fn video(path: &str, edge: u32) -> Result<DynamicImage, String> {
    shell(path, edge)
  }

  /// Explorer's thumbnail for the file. THUMBNAILONLY: fail rather than return the file-type icon
  /// when no codec is installed.
  fn shell(path: &str, edge: u32) -> Result<DynamicImage, String> {
    // One at a time. Video and HEIC thumbnails are decoded on the graphics card (DXVA); several
    // thumbnail workers doing it at once exhausted a 3 GB card and old drivers then crashed
    // Windows (VIDEO_TDR_FAILURE, insufficient resources) instead of recovering.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
      // Thumbnail workers are plain threads; joining the multithreaded apartment is cheap and
      // harmless if it's already joined.
      let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
      let factory: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).map_err(|e| e.to_string())?;
      let size = SIZE { cx: edge as i32, cy: edge as i32 };
      let hbmp = factory
        .GetImage(size, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY)
        .map_err(|e| format!("no Windows thumbnail ({e})"))?;
      let obj = HGDIOBJ(hbmp.0);
      let mut bm = BITMAP::default();
      if GetObjectW(obj, std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut BITMAP as *mut _)) == 0 {
        let _ = DeleteObject(obj);
        return Err("unreadable thumbnail bitmap".into());
      }
      let (w, h) = (bm.bmWidth.max(1), bm.bmHeight.abs().max(1));
      let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
          biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
          biWidth: w,
          biHeight: -h, // top-down rows
          biPlanes: 1,
          biBitCount: 32,
          biCompression: BI_RGB.0,
          ..Default::default()
        },
        ..Default::default()
      };
      let mut bgra = vec![0u8; (w * h * 4) as usize];
      let dc = CreateCompatibleDC(None);
      let rows = GetDIBits(dc, hbmp, 0, h as u32, Some(bgra.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
      let _ = DeleteDC(dc);
      let _ = DeleteObject(obj);
      if rows == 0 {
        return Err("could not read thumbnail pixels".into());
      }
      let mut rgb = RgbImage::new(w as u32, h as u32);
      for (px, src) in rgb.pixels_mut().zip(bgra.chunks_exact(4)) {
        *px = image::Rgb([src[2], src[1], src[0]]);
      }
      Ok(DynamicImage::ImageRgb8(rgb))
    }
  }
}

#[cfg(target_os = "macos")]
mod imp {
  use image::DynamicImage;
  use std::process::{Command, ExitStatus, Stdio};
  use std::sync::atomic::{AtomicU64, Ordering};
  use std::time::{Duration, Instant};

  static SEQ: AtomicU64 = AtomicU64::new(0);

  fn temp(ext: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("picaluma-{}-{}.{ext}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)))
  }

  /// Runs a macOS tool quietly and stops it after `limit`. Quick Look never returns for some
  /// files; without a limit each one kept a thumbnail worker until no thumbnails were made at all.
  pub(super) fn run(cmd: &mut Command, limit: Duration) -> Result<ExitStatus, String> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let started = Instant::now();
    loop {
      match child.try_wait() {
        Ok(Some(status)) => return Ok(status),
        Ok(None) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(15)),
        other => {
          let _ = child.kill();
          let _ = child.wait();
          return Err(other.err().map_or_else(|| format!("no answer in {} s", limit.as_secs()), |e| e.to_string()));
        }
      }
    }
  }

  /// `sips` converts anything ImageIO reads (HEIC, AVIF, PSD, RAW) to JPEG.
  pub fn image(path: &str, edge: u32) -> Result<DynamicImage, String> {
    let out = temp("jpg");
    let status = run(
      Command::new("sips").args(["-s", "format", "jpeg", "-s", "formatOptions", "85", "-Z", &edge.to_string(), path, "--out"]).arg(&out),
      Duration::from_secs(60),
    );
    let bytes = std::fs::read(&out);
    let _ = std::fs::remove_file(&out);
    let status = status.map_err(|e| format!("sips: {e}"))?;
    let bytes = bytes.map_err(|e| format!("sips produced no output ({status}): {e}"))?;
    let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    // sips may or may not rotate the pixels; trust the converted JPEG's own orientation tag.
    let o = crate::thumbs::exif_orientation(&bytes).unwrap_or(1);
    Ok(crate::thumbs::apply_orientation(img, o))
  }

  /// Quick Look renders a frame of any video macOS can play.
  pub fn video(path: &str, edge: u32) -> Result<DynamicImage, String> {
    let dir = temp("ql");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ran = run(Command::new("qlmanage").args(["-t", "-s", &edge.to_string(), "-o"]).arg(&dir).arg(path), Duration::from_secs(15));
    let png = std::fs::read_dir(&dir).ok().and_then(|mut d| d.find_map(|e| e.ok().map(|e| e.path())));
    let result = match (ran, png) {
      (Err(e), _) => Err(format!("Quick Look: {e}")),
      (Ok(_), Some(p)) => image::open(&p).map_err(|e| e.to_string()),
      (Ok(_), None) => Err("Quick Look made no thumbnail".into()),
    };
    let _ = std::fs::remove_dir_all(&dir);
    result
  }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
  use image::DynamicImage;
  use std::process::{Command, Stdio};

  pub fn image(_path: &str, _edge: u32) -> Result<DynamicImage, String> {
    Err("this format needs a system decoder, which isn't available on Linux".into())
  }

  /// A frame one second in (or the first frame for very short clips), via ffmpeg if installed.
  pub fn video(path: &str, edge: u32) -> Result<DynamicImage, String> {
    for at in ["1", "0"] {
      let out = Command::new("ffmpeg")
        .args(["-v", "error", "-ss", at, "-i", path, "-frames:v", "1", "-vf"])
        .arg(format!("scale='min({edge},iw)':-2"))
        .args(["-f", "image2pipe", "-vcodec", "mjpeg", "-"])
        .stderr(Stdio::null())
        .output();
      if let Ok(o) = out {
        if !o.stdout.is_empty() {
          return image::load_from_memory(&o.stdout).map_err(|e| e.to_string());
        }
      }
    }
    Err("no video frame (install ffmpeg for video thumbnails)".into())
  }
}

#[cfg(all(test, target_os = "macos"))]
mod tool_tests {
  use std::process::Command;
  use std::time::{Duration, Instant};

  #[test]
  fn a_stuck_tool_is_stopped() {
    let t = Instant::now();
    assert!(super::imp::run(Command::new("sleep").arg("30"), Duration::from_millis(200)).is_err());
    assert!(t.elapsed() < Duration::from_secs(5));
    assert!(super::imp::run(&mut Command::new("true"), Duration::from_secs(5)).unwrap().success());
  }
}

#[cfg(test)]
mod heif_tests {
  /// `HEIF_SAMPLE=path\to\photo.heic cargo test --lib heif_tests -- --ignored --nocapture`
  #[test]
  #[ignore]
  fn decodes_a_real_heic_without_the_system() {
    let path = std::env::var("HEIF_SAMPLE").expect("set HEIF_SAMPLE");
    let t = std::time::Instant::now();
    let img = super::heif(&path, 720).expect("decodes");
    println!("{}x{} in {:?}", img.width(), img.height(), t.elapsed());
    assert!(img.width().max(img.height()) == 720);
    // Same picture through the system decoder: same shape and colours (small differences from scaling).
    let own = img.to_rgb8();
    let sys = super::imp::image(&path, 720).expect("system decodes");
    let sys = sys.resize_exact(own.width(), own.height(), image::imageops::FilterType::Triangle).to_rgb8();
    let (w, h) = (sys.width().min(own.width()), sys.height().min(own.height()));
    println!("system {}x{}", sys.width(), sys.height());
    let mut diff = 0f64;
    for y in 0..h {
      for x in 0..w {
        let (a, b) = (own.get_pixel(x, y), sys.get_pixel(x, y));
        diff += (0..3).map(|c| (a[c] as f64 - b[c] as f64).abs()).sum::<f64>() / 3.0;
      }
    }
    let mean = diff / (w * h) as f64;
    println!("mean difference per channel: {mean:.1} / 255");
    assert!(mean < 12.0);
  }
}
