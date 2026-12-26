# Picaluma for iPhone and Android

One repository, one app. The phone apps are built from the same Rust core and the same React
code as the desktop app (Tauri 2 mobile), so a fix in search, albums or effects reaches every
platform. iPhone comes first; Android uses the same structure.

## How it fits together

Phone photos and online drives are ordinary rows in Picaluma's library. Only where the bytes
come from differs, and the start of the `path` says which:

| Path | Source | Thumbnails | Full picture |
|---|---|---|---|
| `C:\…`, `/Users/…` | Disk (desktop) | Decoded by Picaluma | The file |
| `phone:/<id>/photo.jpg` | Phone photo library | The system's photo library | The system, from iCloud if needed |
| `dropbox:/trips/img.jpg` | Dropbox | Dropbox, 25 per request | A 2048 px version; the original on zoom |

So the grid, folder list, search, stars, albums and captions work the same on all of them.

```
src-tauri/src/remote.rs      Shared: paths, writing listings to the library, thumbnails, pictures
src-tauri/src/phone_ios.rs   iPhone photo library (PhotoKit)
src-tauri/src/dropbox.rs     Dropbox: sign-in, listing, batched thumbnails
src-tauri/gen/apple          Xcode project
src/mobile/                  Phone layout: tabs, grid, viewer, sheets
```

## Speed

- Thumbnails come from the photo library at grid size, never from full pictures, and are cached.
- The grid is virtualised and uses the phone's own momentum scrolling.
- Newest request first: what is on screen loads before what was scrolled past.
- The folder list, search and grid work offline from the library; only bytes need the network.

## The phone's own look

The desktop keeps Picasa's layout; the phone doesn't copy it. Pictures fill the screen as squares,
bars are see-through, and there is a light and a dark look (`mobile.css`, `--m-…`).

- Tabs: Photos (every folder in one grid), Folders, Albums (with Starred, Movies, Places), Search.
- `nav.ts` holds what is open. A `Source` says what a grid shows; `Seq` is its pictures as one row,
  which the viewer swipes through, from one month into the next.
- `PhotoGrid.tsx` lays out per folder, not per picture, so 560,000 pictures cost nothing to resize.
- Pinching draws the rows at the next size down, enlarged, so the screen stays full and the picture
  between the fingers stays there; passing a size fades a copy of the old rows. Letting go glides
  to the nearest of 2, 3, 4, 6 or 9 across.
- In the viewer the next picture is current as soon as the finger lifts, so quick swipes don't wait.

## Steps

1. iPhone: builds and runs, phone photos, folders, grid, viewer, search, stars, albums.
2. iPhone: Dropbox sign-in, choosing folders, browsing.
3. TestFlight, then the App Store.
4. iPhone: basic edits (the desktop's effects), captions, sharing, iPad layout.
5. Android: photo library through MediaStore, the rest shared. Then Google Play.
6. More drives: Google Drive, OneDrive.

## Rules

- Pictures on the phone or in Dropbox are never changed. Stars, captions and edits stay in
  Picaluma's own library.
- Dropbox access is read-only and its key is kept in the Keychain.
- Nothing is sent to anyone but the drive the user connects.

## Very big phone libraries

Tested on a phone with 560,000 pictures. What that needs:

- The photo library is read whole only once (the newest 500 pictures first). Afterwards only what
  changed since is read; the whole list takes half a minute.
- The first import grows its batches, because random picture ids make every batch rewrite the index.
- Thumbnails are made in advance for the newest 1,500 pictures only; the cache stays under 500 MB.
- The grid holds 6 million pixels of the library at a time and moves on as you scroll: browsers cap a page at 16 to 33 million.
