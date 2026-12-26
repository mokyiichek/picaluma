import { useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { selectVisible, useStore } from "../store";
import { CollapseIcon, FolderIcon, PicturesIcon, StarIcon } from "../components/Icons";
import { isDriveFolder } from "./sources";

type Row =
  | { kind: "section"; key: string; label: string }
  | { kind: "folder"; id: number; name: string; count: number }
  | { kind: "album"; id: number; name: string; count: number }
  | { kind: "starred" }
  | { kind: "drives" };

const ROW = 44;

/** The desktop's left panel: albums and folders. Slides in on a phone, stays open on a tablet. */
export default function Drawer({ open, onClose, onDrives }: { open: boolean; onClose: () => void; onDrives: () => void }) {
  const visible = useStore(selectVisible);
  const folders = useStore((s) => s.snapshot?.folders);
  const albums = useStore((s) => s.snapshot?.albums);
  const albumView = useStore((s) => s.albumView);
  const current = useStore((s) => s.currentFolderId);
  const starredOnly = useStore((s) => s.starredOnly);
  const starredCount = useStore((s) => s.starred.size);
  const [shut, setShut] = useState<Set<string>>(new Set());
  const scroll = useRef<HTMLDivElement>(null);

  const rows = useMemo(() => {
    const list = albumView != null ? (folders ?? []).map((folder) => ({ folder, photos: folder.photos })) : visible.filter((v) => !v.folder.hidden);
    const out: Row[] = [{ kind: "section", key: "albums", label: `Albums (${(albums?.length ?? 0) + 1})` }];
    if (!shut.has("albums")) {
      out.push({ kind: "starred" });
      for (const a of albums ?? []) out.push({ kind: "album", id: a.id, name: a.name, count: a.photos.length });
    }
    const add = (key: string, label: string, part: typeof list) => {
      out.push({ kind: "section", key, label: `${label} (${part.length.toLocaleString()})` });
      if (!shut.has(key)) for (const { folder, photos } of part) out.push({ kind: "folder", id: folder.id, name: folder.name, count: photos.length });
    };
    add("phone", "On this phone", list.filter((v) => !isDriveFolder(v.folder.path)));
    add("drives", "Online drives", list.filter((v) => isDriveFolder(v.folder.path)));
    if (!shut.has("drives")) out.push({ kind: "drives" });
    return out;
  }, [visible, folders, albums, albumView, shut]);

  const v = useVirtualizer({ count: rows.length, getScrollElement: () => scroll.current, estimateSize: () => ROW, overscan: 12 });
  const toggle = (key: string) => {
    const next = new Set(shut);
    next.has(key) ? next.delete(key) : next.add(key);
    setShut(next);
  };
  const go = (act: () => void) => () => {
    act();
    onClose();
  };
  const s = useStore.getState;

  const row = (r: Row) => {
    switch (r.kind) {
      case "section":
        return (
          <button className="m-section" onClick={() => toggle(r.key)}>
            <CollapseIcon open={!shut.has(r.key)} />
            {r.label}
          </button>
        );
      case "starred":
        return (
          <button className={`m-row${starredOnly && albumView == null ? " sel" : ""}`} onClick={go(() => (s().openAlbum(null), s().setStarredOnly(!starredOnly)))}>
            <StarIcon size={18} />
            <span>Starred Photos</span>
            <em>{starredCount.toLocaleString()}</em>
          </button>
        );
      case "album":
        return (
          <button className={`m-row${albumView === r.id ? " sel" : ""}`} onClick={go(() => s().openAlbum(albumView === r.id ? null : r.id))}>
            <PicturesIcon size={18} />
            <span>{r.name}</span>
            <em>{r.count.toLocaleString()}</em>
          </button>
        );
      case "folder":
        return (
          <button className={`m-row${albumView == null && r.id === current ? " sel" : ""}`} onClick={go(() => s().selectFolder(r.id))}>
            <FolderIcon size={18} />
            <span>{r.name}</span>
            <em>{r.count.toLocaleString()}</em>
          </button>
        );
      case "drives":
        return (
          <button className="m-row m-more" onClick={onDrives}>
            <span>Dropbox folders…</span>
          </button>
        );
    }
  };

  return (
    <>
      <div className={`m-shade${open ? " open" : ""}`} onClick={onClose} />
      <nav className={`m-drawer${open ? " open" : ""}`} ref={scroll}>
        <div style={{ height: v.getTotalSize(), position: "relative" }}>
          {v.getVirtualItems().map((it) => (
            <div key={it.key} style={{ position: "absolute", left: 0, right: 0, top: it.start, height: ROW }}>
              {row(rows[it.index])}
            </div>
          ))}
        </div>
      </nav>
    </>
  );
}
