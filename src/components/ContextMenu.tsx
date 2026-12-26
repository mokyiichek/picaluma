import { isMac } from "../platform";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api } from "../api";
import { Edit } from "../effects";
import { isPersonId, isPicture, isProjectId, PERSON_BASE, PROJECT_BASE, selectVisible, useStore } from "../store";
import { remakeProject } from "../projects";
import { Item, MenuEntry } from "./MenuBar";
import {
  copyEffects,
  deleteFolder,
  deletePhotos,
  emailPhotos,
  exportHtml,
  exportPhotos,
  moveFolder,
  moveToNewFolder,
  pasteEffects,
  printPhotos,
  removeFromAlbum,
  renameFolder,
  renamePictures,
  setAsDesktop,
  transferPhotos,
  setPicturesHidden,
  revertEdits,
} from "../actions";
import { recordEdits } from "../undo";
import { copyPicture } from "../share";
import { askText, confirmAsk, notify } from "../dialogs";
import { addHiddenPassword, changeHiddenPassword, hideFolders, removeHiddenPassword, toggleHiddenFolders } from "../hiddenFolders";
import { directions } from "../sorting";

const sep: MenuEntry = { label: "", sep: true };

/** Sort Folder By / Sort Album By: Date, Recent Changes, Name, Size, and which way. `id` < 0 is an
 *  album (which can also keep the order pictures were added); the order is kept per folder. */
function sortEntry(id: number, current: string, reverse: boolean): MenuEntry {
  const album = id < 0;
  const opts: [string, string][] = [
    ...(album ? ([["Order Added", ""]] as [string, string][]) : []),
    ["Date", album ? "date" : ""],
    ["Recent Changes", "modified"],
    ["Name", "name"],
    ["Size", "size"],
  ];
  const apply = (sort: string, rev: boolean) => api.setSort(id, sort, rev).then(() => useStore.getState().loadSnapshot());
  return {
    label: album ? "Sort Album By" : "Sort Folder By",
    submenu: [
      ...opts.map(([label, sort]) => ({ label, checked: current === sort, action: () => apply(sort, false) })),
      sep,
      ...directions(album && current === "" ? "added" : current).map((label, i) => ({ label, checked: reverse === (i === 1), action: () => apply(current, i === 1) })),
    ],
  };
}

export function rotateSelected(deg: number) {
  const s = useStore.getState();
  const pics = [...s.selected].filter((id) => isPicture(s, id));
  recordEdits("Rotate", pics, () => {
    for (const id of pics) {
      const list: Edit[] = [...(s.edits.get(id) ?? []), { op: "rotate", v: deg }];
      s.setPhotoEdits(id, list);
    }
  });
}

/** Right-click menus for photos and folders, mirroring Picasa's entries. */
export default function ContextMenu() {
  const menu = useStore((s) => s.contextMenu);
  const close = () => useStore.getState().openContextMenu(null);
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x: 0, y: 0 });
  // A Mac two-finger click (or Control-click) opens the menu on the press, so letting go lands
  // on the item under the pointer, which used to pick it ("Rename Folder" out of nowhere). An item
  // only acts on a press made inside the menu, or on a release well after the menu opened.
  const openedAt = useRef(0);
  const pressedInside = useRef(false);
  const ready = () => pressedInside.current || performance.now() - openedAt.current > 500;

  useEffect(() => {
    if (!menu) return;
    // The click that opened the menu must not close it. On a Mac a right-click or Control-click
    // can deliver its mouse-down (and a focus change) after the menu event, which closed the menu
    // the moment it appeared.
    const opened = performance.now();
    openedAt.current = opened;
    pressedInside.current = false;
    const settled = () => performance.now() - opened > 350;
    const onDown = (e: MouseEvent) => settled() && !ref.current?.contains(e.target as Node) && close();
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && close();
    const onBlur = () => settled() && close();
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("blur", onBlur);
    };
  }, [menu]);

  // Keep the menu on screen.
  useLayoutEffect(() => {
    if (!menu || !ref.current) return;
    const r = ref.current.getBoundingClientRect();
    setPos({ x: Math.min(menu.x, window.innerWidth - r.width - 4), y: Math.min(menu.y, window.innerHeight - r.height - 4) });
  }, [menu]);

  if (!menu) return null;
  const projectId = menu.kind === "project" ? menu.projectId! : menu.kind === "folder" && isProjectId(menu.folderId!) ? PROJECT_BASE - menu.folderId! : null;
  const personId = menu.kind === "person" ? menu.personId! : menu.kind === "folder" && isPersonId(menu.folderId!) ? PERSON_BASE - menu.folderId! : null;
  const albumId = menu.kind === "album" ? menu.albumId! : menu.kind === "folder" && menu.folderId! < 0 && personId == null && projectId == null ? -menu.folderId! : null;
  const entries =
    menu.kind === "hidden" ? hiddenEntries() : menu.kind === "photo" ? photoEntries() : projectId != null ? projectEntries(projectId) : personId != null ? personEntries(personId) : albumId != null ? albumEntries(albumId) : folderEntries(menu.folderId!);

  return (
    <div className="menu-drop context" ref={ref} style={{ left: pos.x, top: pos.y, position: "fixed" }} onMouseDown={() => (pressedInside.current = true)}>
      {entries.map((e, i) => (e.sep ? <div key={i} className="menu-sep" /> : <Item key={i} e={e} close={close} bold={i === 0} ready={ready} />))}
    </div>
  );
}

function photoEntries(): MenuEntry[] {
  const s = useStore.getState();
  const ids = [...s.selected];
  const one = ids.length === 1 ? ids[0] : null;
  const withPath = (fn: (path: string) => void) => (one != null ? () => api.getPhoto(one).then((p) => fn(p.path)) : undefined);
  return [
    { label: "View and Edit", shortcut: "Enter", action: one != null ? () => s.openEditor(one) : undefined },
    { label: "Add to Album...", action: ids.length ? () => s.setAlbumPicker(ids) : undefined },
    ...(s.albumView != null
      ? [{ label: "Remove from Album", shortcut: "Delete", action: () => removeFromAlbum(s.albumView!, ids) } as MenuEntry]
      : []),
    sep,
    { label: "Rotate Clockwise", shortcut: "Ctrl+R", action: ids.some((id) => isPicture(s, id)) ? () => rotateSelected(90) : undefined },
    { label: "Rotate Counterclockwise", shortcut: "Ctrl+Shift+R", action: ids.some((id) => isPicture(s, id)) ? () => rotateSelected(-90) : undefined },
    sep,
    { label: "Copy All Effects", action: one != null && s.edits.has(one) ? () => copyEffects(one) : undefined },
    { label: "Paste All Effects", action: s.copiedEdits ? () => pasteEffects(ids) : undefined },
    { label: "Undo all Edits", action: ids.some((id) => s.edits.has(id)) ? () => revertEdits(ids) : undefined },
    sep,
    { label: ids.every((id) => s.starred.has(id)) ? "Remove Star" : "Add Star", shortcut: "Ctrl+Shift+8", action: () => s.toggleStar(ids) },
    ids.some((id) => s.hidden.has(id))
      ? { label: "Unhide", action: () => setPicturesHidden(ids, false) }
      : { label: "Hide", action: ids.length ? () => setPicturesHidden(ids, true) : undefined },
    sep,
    { label: "Move to Folder...", action: ids.length ? () => transferPhotos(ids, false) : undefined },
    { label: "Copy to Folder...", action: ids.length ? () => transferPhotos(ids, true) : undefined },
    { label: "Move to New Folder...", action: ids.length ? () => moveToNewFolder(ids) : undefined },
    sep,
    { label: "Rename...", shortcut: "F2", action: ids.length ? () => renamePictures(ids) : undefined },
    { label: "Open File", shortcut: "Ctrl+Shift+O", action: withPath((p) => api.openInDefaultApp(p)) },
    { label: "Copy Picture", shortcut: "Ctrl+C", action: one != null ? () => copyPicture(one) : undefined },
    { label: "Set as Desktop", action: one != null ? () => setAsDesktop(one) : undefined },
    sep,
    { label: "Print...", shortcut: "Ctrl+P", action: ids.length ? () => printPhotos(ids) : undefined },
    { label: "E-Mail...", shortcut: "Ctrl+E", action: ids.length ? () => emailPhotos(ids) : undefined },
    { label: "Export Picture to Folder...", shortcut: "Ctrl+Shift+S", action: ids.length ? () => exportPhotos(ids) : undefined },
    sep,
    { label: "Locate on Disk", shortcut: "Ctrl+Enter", action: withPath((p) => revealItemInDir(p)) },
    { label: "Delete from Disk", shortcut: isMac ? "Ctrl+Delete" : "Delete", action: ids.length ? () => deletePhotos(ids) : undefined },
    { label: "Delete Permanently", shortcut: isMac ? "Alt+Ctrl+Delete" : "Shift+Delete", action: ids.length ? () => deletePhotos(ids, true) : undefined },
    { label: "Copy Full Path", action: withPath((p) => navigator.clipboard.writeText(p)) },
    sep,
    { label: "Tags...", shortcut: "Ctrl+T", action: () => !(s.showProps && s.sidePanel === "tags") && s.toggleTags() },
    { label: "People in Picture...", action: one != null ? () => !(s.showProps && s.sidePanel === "people") && s.togglePeople() : undefined },
    ...(s.personView != null
      ? [
          {
            label: "Make This the Person's Picture",
            action:
              s.personView != null && one != null
                ? () =>
                    api.facesInPhoto(one).then(async (faces) => {
                      const f = faces.find((x) => x.personId === s.personView && x.state === 1);
                      if (f) {
                        await api.setPersonCover(s.personView!, f.id);
                        await s.loadSnapshot();
                      }
                    })
                : undefined,
          },
        ]
      : []),
    { label: "Properties", shortcut: "Alt+Enter", action: () => !(s.showProps && s.sidePanel === "props") && s.toggleProps() },
  ];
}

function albumEntries(albumId: number): MenuEntry[] {
  const s = useStore.getState();
  const album = s.snapshot?.albums.find((a) => a.id === albumId);
  if (!album) return [];
  return [
    { label: "View Album", action: () => s.openAlbum(albumId) },
    { label: "View Slideshow", shortcut: "Ctrl+4", action: album.photos.length ? () => s.startSlideshow(album.photos) : undefined },
    sortEntry(-albumId, album.sort ?? "", !!album.reverse),
    sep,
    {
      label: "Rename Album...",
      action: async () => {
        const n = await askText("Album name:", album.name, "Rename");
        if (n && n !== album.name) s.renameAlbum(albumId, n);
      },
    },
    {
      label: "Delete Album",
      action: async () => {
        if (await confirmAsk(`Delete the album "${album.name}"?\n\nOnly the album is removed — the pictures stay in their folders.`, { ok: "Delete Album" })) s.deleteAlbum(albumId);
      },
    },
  ];
}

/** Right-click on a project (a collage or movie that was made). */
function projectEntries(projectId: number): MenuEntry[] {
  const s = useStore.getState();
  const p = s.snapshot?.projects?.find((x) => x.id === projectId);
  if (!p) return [];
  return [
    { label: "View Pictures", action: () => s.openProject(projectId) },
    { label: p.kind === "movie" ? "Play Movie" : "Open Collage", action: p.output ? () => api.openInDefaultApp(p.output).catch((e) => notify(String(e), "error")) : undefined },
    { label: "Locate on Disk", shortcut: "Ctrl+Enter", action: p.output ? () => revealItemInDir(p.output).catch(() => {}) : undefined },
    sep,
    { label: "Make Again...", action: p.photos.length ? () => remakeProject(p) : undefined },
    {
      label: "Rename Project...",
      action: async () => {
        const n = await askText("Project name:", p.name, "Rename");
        if (n && n.trim() && n !== p.name) {
          await api.updateProject(projectId, { name: n });
          s.loadSnapshot();
        }
      },
    },
    {
      label: "Remove Project",
      action: async () => {
        if (await confirmAsk(`Remove "${p.name}" from Projects?\n\nThe ${p.kind === "movie" ? "movie" : "collage"} file and the pictures stay where they are.`, { ok: "Remove" })) {
          await api.updateProject(projectId, { delete: true });
          if (useStore.getState().projectView === projectId) useStore.getState().openProject(null);
          s.loadSnapshot();
        }
      },
    },
  ];
}

/** Right-click on a person in the People section. */
function personEntries(personId: number): MenuEntry[] {
  const s = useStore.getState();
  const p = s.snapshot?.people?.find((x) => x.id === personId);
  if (!p) return [];
  return [
    { label: "View Person", action: () => s.openPerson(personId) },
    { label: "View Slideshow", shortcut: "Ctrl+4", action: p.photos.length ? () => s.startSlideshow(p.photos) : undefined },
    { label: `Review Suggestions (${p.suggestions})`, action: p.suggestions ? () => s.setPeopleManager({ tab: "suggestions", person: personId }) : undefined },
    sep,
    {
      label: "Rename Person...",
      action: async () => {
        const n = await askText("Name:", p.name, "Rename");
        if (n && n.trim() && n !== p.name) {
          const id = await api.renamePerson(personId, n);
          await s.loadSnapshot();
          if (s.personView === personId) useStore.getState().openPerson(id);
        }
      },
    },
    {
      label: "Delete Person...",
      action: async () => {
        if (
          await confirmAsk(`Remove the name "${p.name}" from ${p.photos.length.toLocaleString()} pictures?

The pictures stay where they are; only the name tags are removed.`, {
            ok: "Delete Person",
          })
        ) {
          await api.deletePerson(personId);
          if (useStore.getState().personView === personId) useStore.getState().openPerson(null);
          await s.loadSnapshot();
        }
      },
    },
    sep,
    { label: "Print Contact Sheet...", action: p.photos.length ? () => printPhotos(p.photos, "index") : undefined },
    { label: "Export Pictures...", action: p.photos.length ? () => exportPhotos(p.photos) : undefined },
  ];
}

/** Right-click Hidden Folders: open or close it, and its password. */
function hiddenEntries(): MenuEntry[] {
  const s = useStore.getState();
  const locked = !!s.snapshot?.hiddenPassword;
  return [
    { label: s.hiddenOpen ? "Close Hidden Folders" : "Show Hidden Folders", action: () => toggleHiddenFolders() },
    sep,
    locked ? { label: "Change Password...", action: changeHiddenPassword } : { label: "Add a Password...", action: addHiddenPassword },
    { label: "Remove Password...", action: locked ? removeHiddenPassword : undefined },
  ];
}

function folderEntries(folderId: number): MenuEntry[] {
  const s = useStore.getState();
  const folder = s.folderById.get(folderId);
  const photos = selectVisible(s).find((v) => v.folder.id === folderId)?.photos ?? [];
  return [
    {
      label: "Edit Folder Description...",
      action: () => s.setFolderProps(folderId),
    },
    sep,
    { label: "Select All Pictures", shortcut: "Ctrl+A", action: () => s.selectOnly(photos) },
    { label: "Clear Selection", shortcut: "Ctrl+D", action: s.clearSelection },
    { label: "Invert Selection", shortcut: isMac ? "Ctrl+Shift+I" : "Ctrl+I", action: () => s.selectOnly(photos.filter((p) => !s.selected.has(p))) },
    sep,
    { label: "View Slideshow", shortcut: "Ctrl+4", action: () => s.startSlideshow(photos) },
    ...(folder ? [sortEntry(folderId, folder.sort ?? "", !!folder.reverse)] : []),
    { label: "Refresh Thumbnails", action: () => api.rescan() },
    { label: "Picture Collage...", action: photos.length > 1 ? () => s.setCollage(photos) : undefined },
    sep,
    { label: folder?.hidden ? "Unhide Folder" : "Hide Folder", action: folder ? () => hideFolders([folderId], !folder.hidden) : undefined },
    sep,
    { label: "Locate on Disk", shortcut: "Ctrl+Enter", action: folder ? () => revealItemInDir(folder.path) : undefined },
    {
      label: "Remove from Picaluma...",
      action: folder
        ? async () => {
            if (await confirmAsk(`Remove "${folder.name}" from Picaluma?\n\nThe folder and its pictures stay on disk; Picaluma just stops showing it.`, { ok: "Remove" })) api.excludeFolder(folder.path);
          }
        : undefined,
    },
    sep,
    { label: "Rename Folder...", action: folder ? () => renameFolder(folderId) : undefined },
    { label: "Move Folder...", action: folder ? () => moveFolder(folderId) : undefined },
    { label: "Delete Folder...", action: folder ? () => deleteFolder(folderId) : undefined },
    sep,
    { label: "Print Contact Sheet...", shortcut: "Ctrl+Shift+P", action: photos.length ? () => printPhotos(photos, "index") : undefined },
    { label: "Export Folder to...", action: photos.length ? () => exportPhotos(photos) : undefined },
    { label: "Export as HTML Page...", action: folder ? () => exportHtml(folderId) : undefined },
  ];
}
