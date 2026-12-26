# Changelog

## 0.7.71 — 2026-12-26

- One rule for sorting everywhere: dates newest first, names A to Z, sizes biggest first. Pictures inside a folder used to be oldest first while the folders were newest first. The sort menus now say which way they go ("Newest First", "Oldest First") instead of "Reverse". Folders you had reversed keep the order you see.
- New: sort the pictures in a folder or album by Recent Changes (right-click › Sort Folder By), to find what you just edited.

## 0.7.69 — 2026-12-25

- Folder changes show up faster: new, renamed, moved and deleted folders and files now appear within seconds, even while a full scan or a long sync is running.
- Nothing gets missed: when you come back to the Picaluma window, and every few minutes, it quickly checks all watched folders for changes Windows or macOS didn't report. On Windows this includes USB sticks and Google Drive.
- Changing something in a large folder no longer makes Picaluma read everything below it again.
- A drive that was disconnected is watched again when it comes back, without restarting Picaluma.

## 0.7.68 — 2026-12-23

- Mac: fixed movies left as blank grey boxes. One file macOS couldn't make a thumbnail for could stop all the thumbnails after it.
- MP4 and MOV files that have only sound (voice recordings, music) are now shown like MP3 and WAV: an orange wave icon, an MP4 or MOV badge, the sound player, and the length and sound details in Properties.
- MP3 and WAV files no longer show a picture size.

## 0.7.67 — 2026-12-11

- MP3 and WAV sound files are now shown in your folders, each with a wave icon and an MP3 or WAV badge.
- Double-click one to play it inside Picaluma. `/` plays or pauses, and `,` and `.` jump 5 seconds back or forward.
- Properties shows the length, title, artist, album, bit rate, sample rate and channels.
- Search for "audio", "music", "mp3" or "wav" to find them.
- Tools › Options › File Types › "MP3 and WAV audio" turns them on or off. They are on by default.
- Sound files are left out of edits, printing, slideshows and People, like movies.

## 0.7.66 — 2026-12-09

- XMP support: Picaluma reads XMP inside pictures (JPEG, TIFF, DNG and raw files, PNG, HEIC) and in sidecar files (IMG_1234.xmp, IMG_1234.CR2.xmp). A sidecar wins over the file's own copy.
- Keywords become tags (searchable), the description becomes the caption, a rating of 3 stars or more stars the picture, and XMP GPS fills in a missing position. Nothing is written to your files.
- Lightroom edits: develop settings (exposure, contrast, highlights, shadows, whites, blacks, tone curve, white balance, vibrance, saturation, crop, straighten, B&W, vignette) open as Picaluma edits, so the picture looks as it was edited. Lightroom exports that already have them baked in are left alone.
- Properties shows the XMP rating, title, description, keywords, people and Lightroom settings, and where they came from.
- A tag badge on thumbnails marks pictures with XMP information.
- Existing libraries are read for XMP once, in the background.
- Hidden Folders is its own section in the left panel, at the same level as Folders, Projects and People (from 0.7.65).

## 0.7.65 — 2026-12-02

- Hidden Folders is now its own section in the left panel, at the same level as Albums, People, Projects and Folders (shown while any folder is hidden). Click it to open or close it; right-click it for the password.

## 0.7.64 — 2026-12-02

- Office lock files (like "~$Budget.xls", made while a document is open) and macOS "._" copies are no longer listed. Ones already in the library are removed once.
- Hidden Folders: clicking it or a folder inside it no longer makes the folder list jump away. Opening it slides its folders into view, and the folder you click stays highlighted.
- Mac: a two-finger click (or Control-click) on a folder no longer opens Folder Properties or picks a menu item by itself.
- Hide Folder has its own section in the folder menus.
- Hiding a folder offers to protect Hidden Folders with a password while there's none, as Picasa did.
- Edit › Undo / Redo work for Hide Folder and Unhide Folder.

## 0.7.63 — 2026-12-01

- Hidden Folders, as in Picasa: right-click a folder (or the Folder menu) › Hide Folder. It moves to a closed "Hidden Folders" group at the bottom of the folder list and leaves the library, search and timeline. Click the group to show its folders; click again to hide them. Unhide Folder puts a folder back.
- Hidden Folders password: right-click Hidden Folders › Add a Password, Change Password or Remove Password. With a password, the group asks for it every time it opens, and a lock shows next to it.
- Documents filter: "All documents" is now "Only documents" and "Show everything" is now "Turn filter off", so it's clear which one shows only documents.

## 0.7.62 — 2026-12-01

- People: faces are grouped again, much more carefully. Each face is linked only to its closest look-alikes, and groups form from those links. Different people (even look-alike children) no longer pile into one big group. Your existing faces are regrouped once, automatically.
- People Manager, Picasa style: each unknown person shows big faces with ✓ and ✗ under every face. Type a name, then ✓ single faces or "Confirm all"; ✗ takes a face out of the group for good. Suggestions for named people work the same way.
- The People list on the left now lists the unknown people (biggest first). Click one to name them.
- People Manager › Regroup sorts the unnamed faces into people again on demand.
- Search: tag:name (or tag:"two words") finds only pictures with that tag. Picking a tag from the search suggestions uses it. Searching now leaves the People Manager or album view, so results show in the folder list.
- Top filter buttons are in a new order: Star, Faces, Places, Movies, Documents. They use the same icons as the buttons at the bottom right.
- Edit view: AA (compare two pictures) now splits at once. The current picture is pinned on the left, and you move to another one with ← → or the strip.

## 0.7.61 — 2026-11-30

- Word, Excel and PowerPoint files (.docx, .xlsx, .pptx) now show in folders with a thumbnail of the first page, sheet or slide, and open in Picaluma's own viewer — Office isn't needed. Turn pages, sheets and slides with the page bar, Page Up / Page Down or the list on the left; zoom like PDFs. Switch them on or off in Options › File Types. (Older .doc / .xls / .ppt files aren't read.)
- New documents filter next to the movie filter: show only PDFs, Word, Excel or PowerPoint files, or all documents.
- Search: "word", "excel", "powerpoint" or "documents" finds those files.
- Properties: Office files list their pages or sheets, slides, title and author.
- Properties: the thumbnail no longer goes missing after a file whose thumbnail couldn't be shown.

## 0.7.60 — 2026-11-29

- Properties: a picture with a GPS position shows a small map of where it was taken, under the GPS details. Click the map (or the coordinates) to open the place in Google Maps.
- Import: Esc goes back to the library.
- Options › File Types: the note no longer says HEIC needs a Windows extension (Picaluma reads HEIC itself); only AVIF and movies use the system's codecs.

## 0.7.59 — 2026-11-28

- People, Places, Tags and Properties at the bottom right are now separate buttons with the standard space between them.
- The tray is a little taller, so the Star / Rotate buttons and Email / Print / Export have room above and below.
- The date filter has a calendar icon in front and shows the chosen span after it (Show all, Last 20 years … Last year … Last week).

## 0.7.58 — 2026-11-27

- Rotate is greyed out for PDFs and movies (tray buttons, Picture menu and right-click menu), since they can't be rotated.

## 0.7.57 — 2026-11-27

- PDF files are now found in your folders and shown in the library, with page 1 as the thumbnail and a small PDF label.
- Double-click a PDF to read it: every page as a thumbnail down the left, the page fitted to the window, and a page bar (Page 3 of 12) underneath.
- Turn pages with the arrows, Page Up / Page Down, Space, Home / End, the mouse wheel, or by clicking a page on the left. ← / → still go to the next file.
- Zoom with the zoom slider, ↑ / ↓, + / −, or Ctrl+wheel; the page is drawn sharp at every zoom. Drag to move around a zoomed page.
- Pages slide in when you turn them (off with Special effects).
- Searching "pdf" shows only PDFs.
- PDFs are left out of edits, printing, slideshows, movies and face finding; e-mailing and exporting copy the PDF as it is.
- Options › File Types has a PDF documents switch.
- PDFs are drawn by Picaluma itself, so nothing else needs to be installed. Password-protected PDFs can't be shown.

## 0.7.56 — 2026-11-26

- Every button is now the same size: 26 px high, and every icon-only button 28 × 26 with the icon centred — toolbar, filters, folder buttons, tray, side panels and dialogs.
- Buttons in a row sit the same 4 px apart.
- Tray: Star and Rotate line up with the top of the buttons beside them, Email / Print / Export with their bottom.
- Filters: the "Filters" heading is gone and the filter buttons and date slider are centred in the toolbar.
- Date filter slider: a small plain knob that stays on its track.
- Sliders: the knob is centred on its track on the Mac too.

## 0.7.55 — 2026-11-26

- **Rotating a cropped picture animates too** (cropped but not saved, or with other effects drawn on the picture), in the folder view and in Edit view. The picture turns straight away, instead of waiting for its new thumbnail to be drawn and then jumping. In Edit view it no longer shows squashed for a moment while the new rotation is drawn.

## 0.7.54 — 2026-11-26

- **Tooltips on every button**: hovering any button or control shows a pale tooltip box, with a bold heading and a short description for the Edit view's fixes and effects ("I'm Feeling Lucky — Fix the lighting and colour in one click."). Moving on to the next button shows its tooltip at once. Disabled "coming soon" buttons show theirs too.
- Slideshow buttons have tooltips.

## 0.7.53 — 2026-11-26

- **Straighten slider mark is centred on the Mac.** The mark sat off the track's middle, and snapping to level only caught within 0.7°. It now snaps within 1.2° while dragging; the arrow keys still step by 0.1°.
- **Rotating turns the picture** with a quick animation, in the folder view and in Edit view, and on Undo / Redo of a rotate.
- **Edit view slides between pictures**: ← / →, the arrow buttons, the filmstrip and the wheel slide the picture out and the next one in. A sideways trackpad swipe, or dragging the picture sideways, moves to the next or previous picture.
- **↑ / ↓ zoom with a quicker glide.**
- All of these follow Tools › Options › Special effects.

## 0.7.52 — 2026-11-26

- **Straighten slider has a centre mark** (level) and snaps to it when close, like the zoom slider. Double-click the slider to go back to level.
- **Rotate buttons in the tray can be undone.** Rotating from the bottom tray wasn't recorded, so Undo took back something older instead. Every rotate is now "Undo Rotate".
- **Edit view says what Undo / Redo will do**: Edit › "Undo Invert Colors", "Undo Save", "Undo Delete", "Redo Tint" and so on, as in the folder view.

## 0.7.51 — 2026-11-26

- **Undo after Save in Edit view.** Once a picture is saved, the Undo button reads "Undo Save": it puts the original back with its effects as edits again, and Undo then takes them off one by one (for example "Undo Invert Colors"). Ctrl+Z (⌘Z) does the same.
- **Saving a PNG keeps it a PNG.** Save used to write JPEG data into .png files.

## 0.7.50 — 2026-11-25

- **Star and map pin inside the picture.** In the folder view, the star (bottom left) and the map pin (bottom right) now sit inside the picture's corners with a small margin, a little bigger and with a soft shadow so they show on any photo.

## 0.7.49 — 2026-11-25

- **HEIC / HEIF built in.** iPhone photos (.heic, .heif, .hif) are now decoded by Picaluma itself, so they show without installing the Windows HEIF extension. The system's decoder is only used if Picaluma's own can't read a file.
- **Search by file type.** Typing "heif" or "heic" finds every HEIC/HEIF/HIF picture; "jpeg" finds .jpg too, "raw" finds camera RAW files and "video" finds videos.

## 0.7.48 — 2026-11-25

- Edit view zoom slider: the middle mark sits exactly at the centre, and it snaps to true actual size (one picture pixel per screen pixel, also on scaled displays).
- Deleting a picture in Edit view can now be undone there: Ctrl+Z (Edit › Undo Delete) brings it back from the Recycle Bin / Trash and it drops back in.

## 0.7.47 — 2026-11-25

- Edit view zoom slider: a mark in the middle for actual size (100%), and the slider snaps to it when close.
- Deleting in Edit view: the picture drops away like in the folder view, and the next one springs in.
- Edit › Undo / Redo in the folder view: the grid scrolls to the pictures and selects them. Undeleted or unhidden pictures drop back in while the others make room, moved pictures slide back, and pictures whose edits were undone pop. Redo Delete makes the pictures drop away again.

## 0.7.46 — 2026-11-24

- **Livelier delete in the folder view.** A deleted picture lifts, tilts and drops away with a little burst, then the pictures after it ripple into their new places one by one with a slight bounce; pictures moving to the row above hop across, and folder headings move up with them.

## 0.7.45 — 2026-11-24

- **Delete animation.** Deleted pictures shrink away and the rest of the folder glides into their new places, so you can see how the pictures move up.
- **Delete in Edit view** moves on at once: the deleted picture shrinks away and the next one zooms in to take its place (the file moves to the Recycle Bin / Trash in the background).
- Both follow Tools › Options › Special effects.

## 0.7.44 — 2026-11-24

- **Zoom slider in Edit view.** The bottom tray now has a zoom slider while you edit, as in Picasa: left fits the picture to the window, right zooms in up to 8×. Double-click it to fit again.
- **Cropped pictures in Edit view.** A small crop is no longer blown up past its real size, and it is drawn from the full picture so it stays sharp; zooming in draws it again at the bigger size.
- **No flash of the uncropped picture** when opening a cropped or filtered picture from the folder: its edited thumbnail stands in until the full picture is ready.
- **Esc leaves Show Duplicate Files / Find Similar Pictures** and goes back to all pictures.

## 0.7.43 — 2026-11-24

- **Cropped pictures fill their thumbnail.** After a crop, the thumbnail in the folder view stayed as small as the cropped piece. It is now scaled up to the full width or height of its spot, whichever fits, and rendered from the picture itself so it stays sharp.

## 0.7.42 — 2026-11-23

- **Filters you pick stay on the picture.** Effects with settings (Tint, Glow, Soft Focus, Film Grain, Saturation and others) showed on the picture but only counted after Apply, so going back to the folder or to the next picture dropped them and the thumbnail stayed unchanged. Leaving the picture now keeps the effect as you see it; Cancel still drops it, and Ctrl+Z undoes it.

## 0.7.41 — 2026-11-23

- **Undo edits from the folder view.** Effects, tuning, crops and other changes made in Edit view can now be undone back in the library with Ctrl+Z (⌘Z on a Mac), one step at a time, newest first, and redone with Ctrl+Y (⇧⌘Z). Edit › Undo shows which effect it will take off.
- **Edited thumbnails on the Mac.** Pictures with effects such as Film Grain, Tint, Glow or Soft Focus now show those effects on their thumbnails in the folder view on macOS too, not only in the editor.

## 0.7.40 — 2026-11-22

- **Copied pictures show up at once.** Ctrl+drag (Option+drag on a Mac) onto a folder copied the files, but the copies only appeared after a rescan of the whole library, which on a big library could take a long time. The folder is now updated straight away, and Edit › Undo removes the copies just as quickly.
- **Picture frames on thumbnails and exports.** Border, Drop Shadow, Museum Matte and Polaroid now show on the library thumbnails and are drawn into exported, e-mailed, printed and slideshow pictures, as in Picasa, not only in the editor.

## 0.7.39 — 2026-11-22

- **Esc closes Export, E-Mail, Print, Collage and Movie.** Pressing Esc in any of these screens cancels it and goes back to where you were, as in Picasa, on Windows and Mac. While a picture export is running, Esc waits for it rather than cutting it off.

## 0.7.38 — 2026-11-22

- **Redo (Ctrl+Y, ⇧⌘Z on a Mac).** Everything Undo takes back can be done again: move a picture from one folder to another, Undo puts it back, Redo moves it again. The same for copy, hide, delete, and for edits made from the library (rotate, batch effects, paste effects, revert). In Edit view, Undo and Redo work through the picture's edits (crop, filters, rotate…).
- **Edit › Undo / Redo show what they will do** ("Undo Move", "Redo Copy") and are greyed out when there is nothing to undo or redo.

## 0.7.37 — 2026-11-21

- **Ctrl+drag copies.** Hold Ctrl (Option on a Mac) while dragging pictures onto a folder and a green + appears: the pictures are copied there instead of moved, as in Picasa. Edit › Undo (Ctrl+Z) takes the copy back (the copies go to the Recycle Bin / Trash; the originals stay).

## 0.7.36 — 2026-11-21

- **Drag pictures onto a folder.** Click, hold and drag pictures from the library onto a folder in the folder list to move them there on disk (Picaluma asks first). Stars, captions, edits, albums and faces go with them. Dropping onto an album adds them to it.
- **Edit › Undo (Ctrl+Z, ⌘Z on Mac) in the library.** Takes back the last move, hide or delete. Deleted pictures come back out of the Recycle Bin / Trash with their stars, captions, edits, albums and faces. Pictures deleted permanently (Shift+Delete) can't come back.

## 0.7.35 — 2026-11-18

- **Esc clears the search from anywhere.** After searching, pressing Esc now clears the search even when you've clicked into the pictures, not only while typing in the search box. As in Picasa, the library goes back to normal and stays on the folder you were looking at.

## 0.7.34 — 2026-11-16

- **New pictures show in bold.** As in Picasa, a folder with pictures you haven't looked at yet is shown in bold in the folder list, until you open it. Folders already in your library start out plain.

## 0.7.33 — 2026-11-11

- **Folders renamed in capitals show once.** Renaming a folder only in capitals (“holiday photos” → “Holiday Photos”) left the old name in the library next to the new one. Picaluma now shows the folder once, spelled as it is on disk, and its pictures keep their albums, faces and captions. Folders already listed twice are fixed on the next scan.
- **Bigger app icon** — the icon fills more of its space and sits a little higher, so it no longer looks smaller than other apps in the taskbar and Dock.

## 0.7.32 — 2026-11-04

- **The library no longer jumps while you scroll.** When the library refreshed in the background during a mouse-wheel or trackpad scroll (a scan, or files changing in a synced folder), the view could jump away from where you were.
- **Tools menu tidied** — Show Duplicate Files and Find Similar Pictures are now straight under Tools (no Experimental submenu), and Adjust Date and Time moved to the Picture menu.

## 0.7.31 — 2026-11-03

- **Edits stay put.** An effect clicked while the library was refreshing could vanish from the picture and its thumbnail, and the next click could lose it for good. Quick slider changes could also save an older value. Every edit now stays exactly as you made it.
- **Thumbnails always follow your edits**, including Sepia, Glow, Tint and the other effects on every tab.
- **Effects apply in the order you click them** — Tint then Sepia now looks different from Sepia then Tint, the same in Edit view, thumbnails, Save and Export.
- **Effects work on a Mac when saving** — Sepia, B&W, Warmify, Saturation and others are now drawn the same as on Windows.
- **Picaluma tells you about new versions.** A little after it starts, a small panel shows when a new version is out: one click on Update Now downloads it, installs it and restarts Picaluma (Windows and Mac). Turn it off in Tools › Options › General.

## 0.7.30 — 2026-11-02

- **Thumbnails stay right after Save** — applying the same edit again to a saved picture no longer brings back its earlier thumbnail.

## 0.7.29 — 2026-11-02

- **Update from Help › About** — Check for Updates, then Update Now: Picaluma downloads the latest version, checks the download, installs it and restarts. Your library and settings stay as they are. On Linux it opens the download page.
- **Straighten shows in the thumbnail** — thumbnails, the filmstrip and Properties now show a straightened picture, and Vignette too.
- **No flash of the original** — an edited picture's thumbnail no longer shows the untouched picture first, including when zooming back to the library.

## 0.7.28 — 2026-10-30

- **Right-click menus stay open on a Mac** — a right-click or Control-click menu closed the moment it appeared. Control-click no longer also changes the selection (⌘-click adds to it).
- **Right-click works in Edit view** — the picture's menu, as in the library.
- **The map follows the picture** — with Places open, the map goes to where the open or selected picture was taken, if it has a location, and no longer jumps back while a scan runs.

## 0.7.27 — 2026-10-30

- **Much faster with big libraries** — a library that once watched whole drives kept millions of pictures from outside the watched folders, and every refresh read them all. They are now removed when a scan starts, a refresh reads the library about ten times faster, and it no longer makes the rest of the app wait while a scan runs.
- **Properties loads instantly** and lists every detail in the picture: camera, exposure, brightness, lens, GPS (with decimal degrees), resolution, software, and the embedded thumbnail's location, length and size.
- **Strictly one Picaluma at a time**, whichever library it opens.

## 0.7.26 — 2026-10-30

- **Thumbnails always match the file** — a picture changed on disk, or a new picture after a delete, could keep showing an old thumbnail (seen on Mac). Thumbnails now refresh whenever a folder's pictures change.
- **Delete is quicker** — a selection goes to the Recycle Bin / Trash in one step and leaves the grid at once.
- **Only one Picaluma at a time** — starting it again brings the open window to the front instead of running a second copy on the same library.
- **Mouse wheel in Edit view goes to the next / previous picture**, as in Picasa; Ctrl+wheel (pinch on a Mac trackpad) zooms.
- **Save button in Edit view**, beside Back to Library.
- **Basic Fixes buttons use icons** instead of tiny copies of the picture, as in Picasa.
- **Properties panel shows the picture's thumbnail.**
- **Options keeps the same size on every tab**, with equal-width tabs.

## 0.7.25 — 2026-10-29

- **New installs watch only your Pictures folder** — a new library starts with the system Pictures folder (Windows and Mac), not whole drives. Add more folders in Tools › Folder Manager.

## 0.7.24 — 2026-10-28

- **Thumbnails show up straight away while Picaluma is scanning** — every thumbnail, even one already made, waited for the library database, which a big scan keeps busy. Thumbnails now read it on their own, so scrolling, sorting and reversing a folder stay quick during a scan.

## 0.7.23 — 2026-10-28

- **The library thumbnail updates after Save** — after saving a crop, the grid kept showing the
  old, uncropped thumbnail (Edit view and the tray were right). Undo Save updates it too.

## 0.7.22 — 2026-10-28

- **Fixed Windows crashing (blue screen) on PCs with a smaller graphics card** — thumbnails of
  videos and HEIC pictures are made by Windows on the graphics card; Picaluma asked for several
  at once and could run the card out of memory. They are now made one at a time.

## 0.7.21 — 2026-10-27

- **Deleting the picture open in Edit view no longer blanks the window** (seen on Mac, and on
  Windows from the File menu) — Picaluma moves on to the next picture, or back to the library
  after the last one.
- **A saved crop shows in the right shape straight away** — after File › Save, Edit view used
  the picture's old proportions, so a cropped picture looked stretched until reopened.
- **Saving keeps the picture's place in date order** — pictures without a camera date sort by
  file date, which Save used to change to today.
- **No more blank windows** — if a screen ever fails to draw, Picaluma shows what happened with
  *Try Again* and *Reload*, and your pictures and edits stay safe.

## 0.7.20 — 2026-10-26

- **Saved and exported pictures keep their camera details** — File › Save, Save a Copy, Export
  and E-mail used to write pictures without their date taken, camera and exposure; now they keep
  them (turned upright, without the old preview inside).
- **Options, filled in** — new **E-mail** (how to send, picture size), **Export** (size and
  quality), **Privacy** (leave out where pictures were taken when exporting or e-mailing) and
  **Library** tabs (where the library is, its size, Compact, Clear thumbnails, Rescan).
  General: *Open the last folder you looked at*, and reset "Don't ask again" questions. File
  Types: skip tiny pictures (icons, web thumbnails). Slideshow: *Shuffle*.
- **Rename several pictures at once**, as in Picasa — F2 with pictures selected: one name,
  numbered, with the date and the picture size if you like.
- **Tools › Library Statistics** — pictures and movies, size, starred, edited, places, people,
  pictures by year, cameras and file types.
- **Tools › Experimental › Find Similar Pictures** — pictures that look the same even when
  resized, re-saved or lightly edited (not only exact copies).

## 0.7.19 — 2026-10-26

- **Crop on turned pictures** — after Rotate, the Crop tool shows the picture the way you see it
  (it used to show it sideways), the presets pick the right orientation, and the box size shown
  is right. A box over the whole picture removes the crop.
- **Crop presets keep their shape at the edges** of the picture, and dragging a side of a
  fixed-ratio box changes the other side to match. New **Current ratio** preset, as in Picasa.
- **Stars and hidden pictures are kept in each folder's `.picaluma.ini`**, like edits, and
  Picasa's stars (`star=yes`) come across.
- **Folder dates, descriptions and places from Picasa** are picked up from `.picasa.ini`.
- **Tools › Experimental › Show Duplicate Files** — finds exact copies anywhere in the library
  and shows them in their folders; select one to see which folders hold its copies.
- **Tools › Adjust Date and Time** — set the right date for one picture and every selected
  picture moves by the same amount (a camera clock that was wrong). *Camera Dates* goes back.
  The new dates are kept in the folder file; the pictures aren't changed.
- **Tools › Back Up Pictures** — tick folders, choose a drive; only pictures that aren't backed
  up yet (or changed) are copied, with their folder files, so edits and stars travel too.
- **Picture Collage styles**: Picture Pile, Mosaic, Picture Grid, Contact Sheet (with file
  names) and Multiple Exposure.

## 0.7.18 — 2026-10-24

- **Edits are kept with your pictures, the way Picasa did it** — every edit is recorded in a
  small hidden `.picaluma.ini` file in the picture's folder, never in the picture. The edits go
  wherever the folder goes (another computer, a backup, a synced drive).
- **File › Save (Ctrl+S)** writes the edits into the picture, as in Picasa: the original is
  first kept in a hidden `.picalumaoriginals` folder beside it. **File › Undo Save** puts the
  original back, with its edits, so you can carry on changing them. *Save a Copy* still makes a
  separate edited copy.
- **Edits made in Picasa are picked up** from its `.picasa.ini` (crop, straighten, rotate, Fill
  Light and tuning, sharpen, I'm Feeling Lucky, auto fixes and most effects), and pictures saved
  in Picasa can go back to their original with Undo Save (from `.picasaoriginals`).
- **Crop works like Picasa's** — no box until you drag one; Apply, Preview, Reset and Rotate wake
  up once there is a box; the box size shows in the list (*Manual: 603 x 482*); drag any edge or
  corner to resize, inside to move, outside to start again; suggested crops shown as thumbnails.

## 0.7.17 — 2026-10-24

- **Crop works again** — dragging on the picture draws the crop box (before, the first drag
  tried to move a box covering the whole picture, so nothing happened). Crops now also show
  correctly on Mac, where the previous method wasn't supported.
- **Slideshows show your edits** — crops, Straighten and all the effects, not just colour.
- **Folder Manager looks like Picasa's** — Folder List tree on the left; on the right the
  explanation, *For the current folder* with Scan Once ✔, Remove from Picaluma ✖ and Scan
  Always ⟳ (Picasa's marks), the Face Detection switch, and the Watched Folders list; OK,
  Cancel and Help. Resizable.
- **Button and label text no longer spills outside buttons**, on Windows or Mac — buttons grow
  to fit, and long effect names are shortened with the full name in the tooltip.

## 0.7.16 — 2026-10-24

- **AA compare** in Edit view, Picasa's third mode: the picture you're on is pinned on the left
  while you move to others with ← → or the filmstrip — handy for choosing the best of similar
  shots.
- **View › Thumbnail Caption** — show the file name, caption, tags or size under every
  thumbnail.
- **Folder Manager on Mac** uses Picasa for Mac's names: Pictures, Documents, your home folder,
  the disks and *On My Mac*.
- Submenus stay open while the pointer moves to them; Esc closes every dialog; after making a
  collage Picaluma asks before opening the folder.

## 0.7.15 — 2026-10-23

- **Folder Manager, the Picasa way** (*Tools › Folder Manager*) — the folders on your disks as a
  tree with Picasa's marks; for the selected folder choose **Scan Once**, **Remove from
  Picaluma** or **Scan Always**; the watched folders listed on the right (click one to find it
  in the tree). Changes apply with OK.
- **Projects** — a new section in the left panel lists the collages and movies you make. Click
  one to see the pictures it was made from; right-click to play or open it, find it on disk,
  **Make Again** with the same options, rename or remove it.
- **Mac: the standard menu bar** — on macOS the menus now sit in the system menu bar at the top
  of the screen, as Picasa for Mac did: an app menu with About, Preferences and Quit, the usual
  Edit commands for text, and ⌘ shortcuts. Windows and Linux keep the menu row in the window.
- **Dialogs** follow one Picasa-style standard on every platform: caption with the app icon,
  standard-size buttons with the default one highlighted, consistent widths, and Esc closes.

## 0.7.14 — 2026-10-23

- **Movie** (*Create › Movie*, or the movie button above a folder), Picasa's Movie Maker: the
  pictures as a video with a title card, a soundtrack (faded out at the end), Dissolve / Pan and
  zoom / Cut transitions, slide length, 720p or 1080p, captions and full-frame crop. Edits are
  included. Saved as MP4 (WebM where MP4 recording isn't available); made on this computer, in
  real time.
- **Crop › Preview** — see the picture cropped before applying; press again to keep adjusting.

## 0.7.13 — 2026-10-22

- **Double-click a folder** (in the folder list, or its title above the pictures) for **Folder
  Properties**, as in Picasa: rename it, set its date (or *Automatic date* from the pictures),
  choose music for its slideshow, and add the place taken and a description. *Edit Folder
  Description* opens the same window.
- **Sort Folder By** now matches Picasa: Name, Date, Size and **Reverse order** (albums too).
- The ▾ sort menu uses Picasa's wording and adds **Sort People by Name / Amount / Top 10**.

## 0.7.12 — 2026-10-22

- **Timeline** (*View › Timeline*, Ctrl+5) — the library's folders in date order on a timeline,
  each shown as a fan of its pictures. ← / → or the mouse wheel to move, click the timeline to
  jump, Enter or *Play* for a slideshow of that folder (Esc comes back to the timeline),
  *Open Folder* to go to it.
- **Thumbnails show edits exactly** — pictures with auto fixes, tuning, Tint, Retouch and other
  pixel effects now show them in the library grid as they will export, instead of an
  approximation.

## 0.7.11 — 2026-10-22

- **Import** (toolbar *Import*, *File › Import From*, Ctrl+M) — pictures and movies from a
  camera, memory card or any folder, shown before copying. Pictures already in the library are
  marked and left out; the rest are copied (keeping their dates, never overwriting) into a new
  folder named after the date they were taken, and can be deleted from the card afterwards.
- **Places** (the tray's pin button, *View › Places*) — a map of where the pictures in the
  folder, or the whole library, were taken, from their GPS positions. Click a pin to select the
  picture. Map from OpenStreetMap (needs the internet); pictures never leave the computer.
- **Mac: Delete no longer freezes the app** — file and library work (delete, move, rename,
  export, People) now runs off the window's main thread, so moving pictures to the Trash can't
  lock up the window.
- **Slideshow options** (*Tools › Options › Slideshow*) — how long each picture shows, cross fade
  / pan and zoom / no transition, captions, and repeat.

## 0.7.10 — 2026-10-21

- **Real photo fixes** — the edits now work on the picture's pixels instead of fixed filters:
  - *I'm Feeling Lucky*, *Auto Contrast* and *Auto Color* measure each photo and stretch its
    levels (Auto Color also removes colour casts, like the orange of indoor lighting).
  - *Fill Light*, *Highlights* and *Shadows* are proper tone curves; *Color Temperature* warms
    or cools; the new **Neutral Color Picker** (Tuning tab) removes a colour cast when you click
    something that should be grey or white.
  - *Sharpen* is a real unsharp mask.
- **Effect settings, as in Picasa** — Sharpen, Saturation, Soft Focus, Glow, Tint, Filtered B&W,
  Focal B&W, Graduated Tint and Vignette open a panel with their sliders and colour pickers,
  previewed live, then *Apply* or *Cancel*. Film Grain, Tint and the blends are now included in
  exports, prints and e-mails exactly as shown.
- **Before and after** — the A / AB buttons in Edit view show the edited picture, or the
  original and the edited one side by side.
- **Crop** — *Rotate* switches the crop between landscape and portrait, and *Custom...* takes any
  ratio.
- **Hold** — the tray's Hold button keeps pictures in the tray while you select more in other
  folders; Email, Print and Export act on all of them.
- **Hide / Unhide** (Picture menu, right-click) and *View › Hidden Pictures*.
- **Recently Updated** in Albums: pictures changed or added in the last 30 days.
- **People's face models are downloaded on request** — the installer is small again (4 MB
  instead of 41 MB). Picaluma asks before downloading the face recognition models (39 MB, once);
  "Not now" is remembered, and the People section and *Tools › Options › Name Tags* keep a
  Download button. Picasa name tags are still imported without them.
- The histogram shows the picture with all its edits.

## 0.7.9 — 2026-10-21

- **People** — Picasa's face features, done on your computer (nothing is uploaded):
  - Faces are found in the background after scanning (the folder you're looking at first), and
    faces that look alike are grouped.
  - **People Manager** (*Tools › People Manager*, Ctrl+Shift+M, or *Unnamed* in the People
    section): type a name under a group to name all its faces at once; click faces to leave them
    out, or *Ignore* faces you don't want to name.
  - **Suggestions** — once someone has a name, faces that look like them are offered as
    "Is this …?" with ✔ and ✖ (or Confirm all). An orange **?** next to a person shows
    suggestions waiting.
  - **Person albums** in the People section, with the person's face; right-click to rename,
    delete (removes only the name tags), review suggestions, print a contact sheet or export.
  - **People panel** (the person button in the tray): who is in the selected picture, with
    "Add a name", ✔/✖ for suggestions and *Remove name*. In Edit view the faces are outlined and
    named, and **Add a person manually** lets you draw a box around a face that was missed.
  - Type a person's name in the search box to find their pictures; the toolbar **Faces** filter
    shows only pictures with people.
  - **Picasa's name tags are imported** from each folder's `.picasa.ini` (once, automatically;
    again from *Tools › Options › Name Tags*).
  - *Picture › Reset Faces* looks again; *Tools › Options › Name Tags* turns face recognition off.
  - Measured on Picasa-tagged family photos: 90% of the faces Picasa's users had tagged were found,
    and different people were rarely suggested as each other (0.6%).
- **Build checks** — pull requests no longer fail when Apple's notarization service is
  unavailable, and builds no longer warn about outdated GitHub Actions.

## 0.7.8 — 2026-10-21

- **Filters like Picasa's** — the toolbar Filters now include **Movies** (show only movies) and
  Picasa's **date slider**: drag it to show only photos from the last 20 years down to the last
  week; double-click it to show everything again. The chosen range appears above the filters.
- **Taskbar icon on Windows** — the taskbar and Alt+Tab showed a blank window icon instead of
  Picaluma's; they now show the Picaluma icon.

## 0.7.7 — 2026-10-21

- **More photo formats** — HEIC/HEIF (iPhone), AVIF, camera RAW from Canon, Nikon, Sony,
  Fujifilm, Olympus, Panasonic, Pentax, Leica, DNG and more (shown from the camera's own
  preview), Photoshop and Targa, alongside JPEG, PNG, GIF, BMP, TIFF and WebP. HEIC, AVIF and
  movie thumbnails come from the computer's own codecs (Windows thumbnails, macOS ImageIO and
  Quick Look).
- **Movies** — MP4, MOV, AVI, MKV, WMV, MPEG, 3GP, AVCHD and WebM appear in their folders with a
  play badge. Double-click to play in the viewer (streamed, so long clips start at once); `/`
  plays or pauses, `,` and `.` jump 5 seconds. Codecs the viewer can't play open in your default
  player. Movies are skipped by slideshows, prints and effects, and exported or e-mailed as they
  are.
- **Tools › Options › File Types** — choose which kinds of files Picaluma looks for, as in
  Picasa. Unticked types leave the library; ticking them again brings them back.
- **Sort Folder By / Sort Album By** — right-click a folder to order its pictures by date taken,
  recent changes, size or name, as in Picasa. Albums can also keep the order pictures were added.
- **Zoom in Edit view** — ↑/↓ (as in Picasa), Page Up/Down, +/− or the mouse wheel; 1 shows
  actual size, 0 fits the window; drag to move around.
- **Shortcuts** — F11 full screen, F1 keyboard shortcuts, and on Mac Control-I inverts the
  selection and F3 renames.

## 0.7.6 — 2026-10-21

- **Steady while scanning** — clicking a folder mid-scan no longer makes the highlight jump to
  another folder. As folders above grow or move during a scan, the view stays on what you're
  looking at, and a glide to a clicked folder follows it to its new position.
- **Scanning priority** — the folder you open is listed and indexed straight away, ahead of the
  running scan, as in Picasa.

## 0.7.5 — 2026-10-20

- **Runs on older computers** — Picaluma now draws its window on the CPU by default instead of
  the graphics card. On a 3 GB graphics card with an older driver, a 700,000-photo library could
  exhaust graphics memory and crash Windows (VIDEO_TDR_FAILURE). Measured: graphics memory used
  by Picaluma fell from 56 MB with only six photos on screen (growing with every thumbnail) to
  0 MB. Recent graphics cards can turn it back on in *Tools › Options*. Thumbnails no longer get
  a graphics layer each.
- **32-bit Windows** installer, and the Mac version now runs on macOS 10.15 Catalina or later
  (Intel and Apple Silicon).
- **New effects** — Redeye (drag a box around each eye), Retouch (click blemishes), Text,
  Pixelate and Focal Zoom, included in export, print, e-mail and collages.

## 0.7.4 — 2026-10-20

- **Delete waits for your answer on Mac** — macOS deleted the picture before the confirmation
  could be answered, so Cancel did nothing. All confirmations, messages and name prompts are now
  Picaluma's own dialogs, which wait on every platform.
- **Delete like Picasa** — Delete Picture / Delete Pictures with "Don't ask again"; permanent
  delete is red and starts on Cancel; removing from an album asks too; when a delete empties a
  folder, Picaluma offers to delete the folder.
- **Live folder watching** — new, changed or removed photos in watched folders appear within
  about two seconds, like Picasa's "Scan Always". No polling.
- **Shortcuts** — Mac permanent delete also accepts ⇧⌫ and ⌥⌫ (besides ⌥⌘⌫); Ctrl+A selects
  the folder wherever the focus is; Ctrl+I inverts the selection (⇧⌘I on Mac, where ⌘I is Get
  Info); ⇧⌘Z redoes on Mac.

## 0.7.3 — 2026-10-19

- **Faster indexing on hard disks and NAS** — dates and camera details now come from the first
  256 KB of each file instead of the whole photo. On a 712,000-photo library the disk, not the
  CPU, was the limit (1% CPU, disk 100% busy). Thumbnails are made as you scroll and by the
  background warmer afterwards.
- **Thumbnail cache cleans itself** — thumbnails no picture uses any more (removed folders,
  changed files, the old cache layout) are deleted after each scan. One library had collected
  31 GB of them.
- **About Picaluma** — a proper window with the app icon, the website's description and
  clickable links.

## 0.7.2 — 2026-10-19

- **Much smaller library file** — the search index kept every replaced entry, so a library of
  11,000 photos had grown to 2 GB. It's now compacted after each scan: that library shrank to
  13 MB, and searches stay at ~2 ms.

## 0.7.1 — 2026-10-19

- **Cloud drives without the downloads** — online-only files in OneDrive, Synology Drive and
  Dropbox, and everything on a Google Drive streaming drive (Windows) or a macOS File Provider
  drive, are listed in seconds but never read in the background, so scanning no longer downloads
  your whole cloud library. Their thumbnails are fetched only when you scroll to them. A file
  you make available offline is indexed on the next scan.
- **Log file** — `picaluma.log` in the library folder (the previous run's is kept), with per-folder
  listing times, for diagnosing slow drives.

## 0.7.0 — 2026-10-19

- **E-mail** — resized copies with your edits, attached to a new message in your mail program
  (Outlook, Thunderbird… on Windows; Mail on macOS; your Linux mail app), or saved to a folder
  for Gmail and other web mail.
- **Export to Folder** — Picasa's dialog: new folder name, original size or resize, quality
  (Automatic / Normal / Maximum / Minimum / Custom), watermark. Unedited JPEGs are copied
  untouched, keeping their camera data.
- **Print** — a print screen with Wallet, 3.5×5, 4×6, 5×7, 8×10, Full Page and Index Print
  (contact sheet) layouts, Shrink or Crop to Fit, borders, copies, Letter/A4 and page previews.
- **Create** — Picture Collage (mosaic or grid), Make a Poster (2×2 to 4×4 pages), Set as
  Desktop, and Folder › Export as HTML Page.
- **Folder views** — Flat or Tree view, and sort by creation date, recent changes, size or name
  (toolbar ▾). Geotagged-photos filter.
- **Editing** — Rename (F2), Save a Copy (Ctrl+S), Copy Picture, Copy / Paste All Effects,
  Picture › Batch Edit.
- **Menus** — every Picasa menu entry that doesn't depend on a Google service now works;
  Google-only entries (Share, web album upload, uploaded filter, Places, Timeline) are gone.
  Help › Keyboard Shortcuts and Check for Updates.
- **New app icon** — simpler: eight tiles on a square grid.
- **macOS** — builds are signed with an Apple Developer ID. One-line Terminal install:
  `curl -fsSL https://ahmok.com/picaluma/install.sh | bash`. Apple notarization (no prompt at
  all) switches on automatically once the developer account's agreement is accepted.

## 0.6.2 — 2026-10-18

- **macOS** — the app is now signed (ad-hoc), so macOS no longer reports it as *damaged*;
  first launch needs one *Open Anyway* in System Settings › Privacy & Security. Build pipeline
  ready for Developer ID signing + Apple notarization (no prompt at all) once the Apple
  certificate is added. Minimum macOS 11.

- **Linux build** — AppImage and .deb (x86-64). Watching / or a whole disk skips /proc, /sys and
  other system trees.

## 0.6.1 — 2026-10-17

- **Delete permanently** — Shift+Delete or Ctrl+Delete on Windows (as in Picasa), ⌥⌘⌫ on Mac
  (as in Finder), with a clear warning. Plain Delete still uses the Recycle Bin / Trash. Also
  in the right-click menu.
- **macOS**
  - HEIC/HEIF pictures (iPhone, Mac camera) are scanned, thumbnailed and shown, using macOS's
    own image converter.
  - ⌘ replaces Ctrl for every shortcut, and menus show Mac key symbols.
  - Watching your home folder or a whole disk skips system folders (~/Library, /System …) and
    app packages (Photos / Lightroom libraries, .app).
  - Delete to Trash without the extra Finder permission prompt.
  - Clear explanations on the macOS prompts for Desktop, Documents, Downloads, external and
    network drives.
  - Accented folder names (stored differently by macOS) and CJK names are found by search.
- **Watch my Pictures folder** — one-click button on first launch (Windows and Mac).
- TIFF pictures now open in the editor on Windows.
- Automated tests run on both Windows and a real Mac in CI.

## 0.6.0 — 2026-10-17

First public-ready release, for **Windows and macOS**.

- **macOS build** — universal .dmg for Apple Silicon and Intel.
- **File management** — Move to Folder, Copy to Folder, Move to New Folder and Delete from
  Disk on pictures; Rename, Move and Delete Folder on folders. Deletes go to the Recycle
  Bin / Trash. Moved pictures keep their stars, tags, captions, edits and albums.
- **Delete key** — deletes the selected pictures (asks first); inside an album it removes
  them from the album; in the editor it deletes the current picture and moves to the next.
- **Left panel** — Albums, People and Folders now open and close independently, like Picasa.
- **Folder highlight** — clicking a folder highlights it immediately and keeps it
  highlighted while the grid glides there.
- Windows installer is now the per-user setup.exe only (the per-machine MSI is retired).

## 0.5.0

- **Albums** — create from a selection, add/remove pictures, rename, delete; album view
  with "Back to Folders".

## 0.4.0

- Gliding folder-to-folder scrolling.
- *Tools › Options › Special effects* switch for all animations.

## 0.3.x

- Progressive two-phase scanning (pictures appear in seconds, details fill in after).
- Picasa-tuned smooth wheel scrolling; scanning progress panel.
- Library database self-repair; thumbnail cache keyed by file path.

## 0.2.0

- Crop and Straighten, Tags panel with Quick Tags, search suggestions, right-click menus,
  Picasa-style scrollbars and controls, faster thumbnails, new app icon.

## 0.1.0

- First version: watched folders, Picasa-style library, instant search, zoom transitions,
  non-destructive editing with 30+ effects, slideshow, export.
