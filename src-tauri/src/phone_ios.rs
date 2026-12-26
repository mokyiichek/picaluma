//! The iPhone's photo library (PhotoKit). Read only.

use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::msg_send;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2_av_foundation::{AVAsset, AVAudioMix, AVURLAsset};
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSArray, NSData, NSDate, NSDictionary, NSSortDescriptor, NSString};
use objc2_photos::{
  PHAccessLevel, PHAsset, PHAssetMediaType, PHAssetResource, PHAuthorizationStatus, PHFetchOptions, PHImageContentMode, PHImageManager, PHImageRequestOptions,
  PHImageRequestOptionsDeliveryMode, PHImageRequestOptionsResizeMode, PHPhotoLibrary, PHVideoRequestOptions,
};
use objc2_ui_kit::UIImage;

use crate::remote::{local_secs, Item, PHONE};

/// "all", "some" (the user picked some pictures), "no" or "ask" (not asked yet).
pub fn access() -> &'static str {
  name(unsafe { PHPhotoLibrary::authorizationStatusForAccessLevel(PHAccessLevel::ReadWrite) })
}

fn name(s: PHAuthorizationStatus) -> &'static str {
  match s {
    PHAuthorizationStatus::Authorized => "all",
    PHAuthorizationStatus::Limited => "some",
    PHAuthorizationStatus::NotDetermined => "ask",
    _ => "no",
  }
}

/// Shows the system's question the first time; afterwards answers at once.
pub fn ask() -> &'static str {
  let (tx, rx) = mpsc::channel();
  let done = RcBlock::new(move |s: PHAuthorizationStatus| {
    let _ = tx.send(name(s));
  });
  unsafe { PHPhotoLibrary::requestAuthorizationForAccessLevel_handler(PHAccessLevel::ReadWrite, &done) };
  rx.recv().unwrap_or("no")
}

/// `phone:/<id>/photo.jpg` ↔ the asset's identifier (which has slashes of its own).
fn path_of(id: &str, video: bool) -> String {
  format!("{PHONE}/{}/{}", id.replace('/', "_"), if video { "movie.mov" } else { "photo.jpg" })
}

fn id_of(path: &str) -> Option<String> {
  Some(path.strip_prefix(PHONE)?.trim_start_matches('/').split('/').next()?.replace('_', "/"))
}

fn secs(d: Option<Retained<NSDate>>) -> i64 {
  d.map(|d| local_secs(d.timeIntervalSince1970() as i64)).unwrap_or(0)
}

fn sorted_by(key: &str, limit: usize) -> Retained<PHFetchOptions> {
  unsafe {
    let options = PHFetchOptions::new();
    let newest = NSSortDescriptor::sortDescriptorWithKey_ascending(Some(&NSString::from_str(key)), false);
    options.setSortDescriptors(Some(&NSArray::from_retained_slice(&[newest])));
    options.setFetchLimit(limit);
    options
  }
}

fn is_video(a: &PHAsset) -> Option<bool> {
  match unsafe { a.mediaType() } {
    PHAssetMediaType::Image => Some(false),
    PHAssetMediaType::Video => Some(true),
    _ => None,
  }
}

/// When a picture last changed. In UTC, so it stays the same when the phone travels.
fn changed_at(a: &PHAsset) -> i64 {
  unsafe { a.modificationDate() }.map(|d| d.timeIntervalSince1970() as i64).unwrap_or(0)
}

fn item(a: &PHAsset) -> Option<Item> {
  let video = is_video(a)?;
  unsafe {
    let taken = secs(a.creationDate());
    let date = chrono::DateTime::from_timestamp(taken, 0).unwrap_or_default();
    Some(Item {
      path: path_of(&a.localIdentifier().to_string(), video),
      name: format!("{}.{}", date.format("%Y-%m-%d %H.%M.%S"), if video { "mov" } else { "jpg" }),
      folder: format!("{PHONE}/{}", date.format("%Y/%Y-%m")),
      folder_name: date.format("%B %Y").to_string(),
      size: 0,
      mtime: changed_at(a),
      taken: Some(taken),
      width: a.pixelWidth() as i64,
      height: a.pixelHeight() as i64,
      place: a.location().map(|l| l.coordinate()).map(|c| (c.latitude, c.longitude)),
      starred: a.isFavorite(),
    })
  }
}

/// Pictures and movies, newest first, grouped by month. `limit` 0: all of them.
pub fn list(limit: usize) -> Vec<Item> {
  autoreleasepool(|_| unsafe {
    let found = PHAsset::fetchAssetsWithOptions(Some(&sorted_by("creationDate", limit)));
    (0..found.count()).filter_map(|i| autoreleasepool(|_| item(&found.objectAtIndex(i)))).collect()
  })
}

/// The pictures added or changed since `since` (see `newest_change`); None when there are more
/// than `most`.
pub fn changed_since(since: i64, most: usize) -> Option<Vec<Item>> {
  autoreleasepool(|_| unsafe {
    let found = PHAsset::fetchAssetsWithOptions(Some(&sorted_by("modificationDate", most + 1)));
    let mut out = Vec::new();
    for i in 0..found.count() {
      let a = found.objectAtIndex(i);
      // The same second is read again: more may have changed in it.
      if changed_at(&a) < since {
        return Some(out);
      }
      out.extend(item(&a));
    }
    (found.count() <= most).then_some(out)
  })
}

/// When anything in the photo library last changed.
pub fn newest_change() -> i64 {
  autoreleasepool(|_| unsafe {
    let found = PHAsset::fetchAssetsWithOptions(Some(&sorted_by("modificationDate", 1)));
    if found.count() == 0 { 0 } else { changed_at(&found.objectAtIndex(0)) }
  })
}

/// How many pictures and movies there are.
pub fn count() -> usize {
  autoreleasepool(|_| unsafe {
    [PHAssetMediaType::Image, PHAssetMediaType::Video].into_iter().map(|t| PHAsset::fetchAssetsWithMediaType_options(t, None).count()).sum()
  })
}

/// The path of every picture: much quicker than listing them.
pub fn paths() -> std::collections::HashSet<String> {
  autoreleasepool(|_| unsafe {
    let found = PHAsset::fetchAssetsWithOptions(None);
    (0..found.count())
      .filter_map(|i| {
        autoreleasepool(|_| {
          let a = found.objectAtIndex(i);
          Some(path_of(&a.localIdentifier().to_string(), is_video(&a)?))
        })
      })
      .collect()
  })
}

fn asset(path: &str) -> Result<Retained<PHAsset>, String> {
  let id = id_of(path).ok_or("not a phone picture")?;
  unsafe {
    let found = PHAsset::fetchAssetsWithLocalIdentifiers_options(&NSArray::from_retained_slice(&[NSString::from_str(&id)]), None);
    if found.count() == 0 {
      return Err("no longer in the photo library".into());
    }
    Ok(found.objectAtIndex(0))
  }
}

/// A JPEG fitted into `edge` pixels, upright. Movies give their first frame. Pictures kept in
/// iCloud are fetched when the phone has only a smaller copy.
pub fn picture(path: &str, edge: u32, quality: f64) -> Result<Vec<u8>, String> {
  autoreleasepool(|_| {
    let asset = asset(path)?;
    let (tx, rx) = mpsc::channel::<Option<Vec<u8>>>();
    let done = RcBlock::new(move |image: *mut UIImage, _info: *mut NSDictionary| {
      let bytes = unsafe { image.as_ref() }.and_then(|i| i.jpeg_representation(quality)).map(|d: Retained<NSData>| d.to_vec());
      let _ = tx.send(bytes);
    });
    unsafe {
      let options = PHImageRequestOptions::new();
      options.setSynchronous(true);
      options.setNetworkAccessAllowed(true);
      options.setDeliveryMode(PHImageRequestOptionsDeliveryMode::HighQualityFormat);
      options.setResizeMode(PHImageRequestOptionsResizeMode::Fast);
      let manager = PHImageManager::defaultManager();
      let size = CGSize { width: edge as f64, height: edge as f64 };
      // The generated binding is typed for the Mac's NSImage; on a phone the block gets a UIImage.
      let _: i32 = msg_send![
        &*manager,
        requestImageForAsset: &*asset,
        targetSize: size,
        contentMode: PHImageContentMode::AspectFit,
        options: &*options,
        resultHandler: &*done
      ];
    }
    rx.recv_timeout(Duration::from_secs(60)).ok().flatten().ok_or_else(|| "the photo library gave no picture".to_string())
  })
}

/// The movie's file, which the player reads in pieces.
pub fn movie_file(path: &str) -> Result<String, String> {
  autoreleasepool(|_| {
    let asset = asset(path)?;
    let (tx, rx) = mpsc::channel::<Option<String>>();
    let done = RcBlock::new(move |av: *mut AVAsset, _mix: *mut AVAudioMix, _info: *mut NSDictionary| {
      let file = unsafe { av.as_ref() }.and_then(|a| {
        let any: &AnyObject = a.as_ref();
        let url = unsafe { any.downcast_ref::<AVURLAsset>()?.URL() };
        url.path().map(|p| p.to_string())
      });
      let _ = tx.send(file);
    });
    unsafe {
      let options = PHVideoRequestOptions::new();
      options.setNetworkAccessAllowed(true);
      PHImageManager::defaultManager().requestAVAssetForVideo_options_resultHandler(&asset, Some(&options), &done);
    }
    rx.recv_timeout(Duration::from_secs(120)).ok().flatten().ok_or_else(|| "this movie can't be played".to_string())
  })
}

/// The name the camera or app gave the file ("IMG_1234.HEIC").
pub fn file_name(path: &str) -> Option<String> {
  autoreleasepool(|_| {
    let asset = asset(path).ok()?;
    let res = unsafe { PHAssetResource::assetResourcesForAsset(&asset) };
    (res.count() > 0).then(|| unsafe { res.objectAtIndex(0).originalFilename() }.to_string())
  })
}
