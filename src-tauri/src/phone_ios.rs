//! The iPhone's photo library (PhotoKit). Read only.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use base64::Engine;
use block2::RcBlock;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, Bool};
use objc2::{msg_send, ClassType};
use objc2_av_foundation::{AVAsset, AVAudioMix, AVURLAsset};
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSArray, NSData, NSDate, NSDictionary, NSKeyedArchiver, NSKeyedUnarchiver, NSSortDescriptor, NSString};
use objc2_photos::{
  PHAccessLevel, PHAsset, PHAssetMediaType, PHAssetResource, PHAuthorizationStatus, PHFetchOptions, PHImageContentMode, PHImageManager, PHImageRequestOptions,
  PHImageRequestOptionsDeliveryMode, PHImageRequestOptionsResizeMode, PHObjectType, PHPersistentChange, PHPersistentChangeToken, PHPhotoLibrary, PHVideoRequestOptions,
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

/// Where the photo library's own change history stands now; `changes_since` reads on from here.
pub fn history_mark() -> Option<String> {
  autoreleasepool(|_| unsafe {
    let token = PHPhotoLibrary::sharedPhotoLibrary().currentChangeToken();
    let data = NSKeyedArchiver::archivedDataWithRootObject_requiringSecureCoding_error(&token, true).ok()?;
    Some(base64::engine::general_purpose::STANDARD.encode(data.to_vec()))
  })
}

/// What was added or changed since a mark, and the paths that are gone. None when the library has
/// to be read whole: the history doesn't go back that far, or more than `most` pictures changed.
pub fn changes_since(mark: &str, most: usize) -> Option<(Vec<Item>, Vec<String>)> {
  let data = base64::engine::general_purpose::STANDARD.decode(mark).ok()?;
  autoreleasepool(|_| unsafe {
    let object = NSKeyedUnarchiver::unarchivedObjectOfClass_fromData_error(PHPersistentChangeToken::class(), &NSData::from_vec(data)).ok()?;
    let token = object.downcast::<PHPersistentChangeToken>().ok()?;
    let history = PHPhotoLibrary::sharedPhotoLibrary().fetchPersistentChangesSinceToken_error(&token).ok()?;
    // None once a change can't be read.
    let ids = Rc::new(RefCell::new(Some(HashSet::<String>::new())));
    let found = ids.clone();
    let each = RcBlock::new(move |change: NonNull<PHPersistentChange>, _stop: NonNull<Bool>| {
      let mut ids = found.borrow_mut();
      match change.as_ref().changeDetailsForObjectType_error(PHObjectType::Asset) {
        Ok(d) => {
          if let Some(ids) = ids.as_mut() {
            for set in [d.insertedLocalIdentifiers(), d.updatedLocalIdentifiers(), d.deletedLocalIdentifiers()] {
              ids.extend(set.iter().map(|id| id.to_string()));
            }
          }
        }
        Err(_) => *ids = None,
      }
    });
    history.enumerateChangesWithBlock(&each);
    let mut ids = ids.borrow_mut().take()?;
    if ids.len() > most {
      return None;
    }
    let mut items = Vec::new();
    if !ids.is_empty() {
      let wanted: Vec<_> = ids.iter().map(|id| NSString::from_str(id)).collect();
      let there = PHAsset::fetchAssetsWithLocalIdentifiers_options(&NSArray::from_retained_slice(&wanted), None);
      for i in 0..there.count() {
        let a = there.objectAtIndex(i);
        ids.remove(&a.localIdentifier().to_string());
        items.extend(item(&a));
      }
    }
    // Asked for but not there any more: deleted or hidden.
    let gone = ids.iter().flat_map(|id| [path_of(id, false), path_of(id, true)]).collect();
    Some((items, gone))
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
