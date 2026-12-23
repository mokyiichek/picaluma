import { isMac, isPlainDoubleClick, mod } from "../platform";
import { CSSProperties, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { faceUrl, Folder, uiLog } from "../api";
import { render } from "../effects";
import { fmtDate, plural } from "../format";
import { isPersonId, isProjectId, PERSON_BASE, selectAlbum, selectPerson, selectProject, selectVisible, useStore } from "../store";
import { remakeProject } from "../projects";
import PeopleManager from "./PeopleManager";
import { useThumbImage } from "../editedThumbs";
import { flipGrid, FlipStart, landIn, popIn, reflowBus } from "../deleteAnim";
import { turnBetween, turnIn } from "../navAnim";
import { useThumbCaption } from "../thumbCaptions";
import ImportView from "./ImportView";
import { CollageIcon, FolderIcon, MovieIcon, PinIcon, PlayIcon, SaveIcon, StarIcon, TagBadgeIcon } from "./Icons";
import { exportPhotos } from "../actions";
import { startPhotoDrag } from "../photoDrag";
import { aspectCache } from "./EditView";
import JogScrollbar from "./JogScrollbar";

type Row =
  | { kind: "head"; folder: Folder; photos: number[]; h: number }
  | { kind: "thumbs"; folderId: number; photos: number[]; h: number };

const HEAD_H = 124;
const SIDE_PAD = 18;
const RESIZE_ANIM_MS = 240;
/** Spring stiffness (rad/s) fitted to Picasa's wheel animation. */
const WHEEL_OMEGA = 16;
/** WebView2 reports ~91 deltaY per notch here; Picasa moves ~117px per notch. */
const WHEEL_PX_PER_DELTA = 1.16;

/** When Picaluma itself last moved the grid; a big jump without one is logged with its cause unknown. */
let movedAt = 0;

/** Moves the grid. Big jumps go in the log with the reason, to track down unexpected ones. */
function moveGrid(el: HTMLElement, top: number, why: string) {
  if (Math.abs(top - el.scrollTop) > el.clientHeight * 2) uiLog(`grid moved (${why}): ${Math.round(el.scrollTop)} -> ${Math.round(top)}`);
  movedAt = performance.now();
  el.scrollTop = top;
}

/** Thumbnails that have already decoded once; remounts show them instantly without a placeholder. */
const loadedThumbs = new Set<number>();
/** Corner labels of Word, Excel and PowerPoint files. */
const OFFICE_BADGE = ["DOC", "XLS", "PPT"];
const AUDIO_BADGE = ["MP3", "WAV", "MP4", "MOV"];
/** A picture's rotation from its edits (0, 90, 180 or 270). */
function rotationOf(edits: { op: string; v?: number }[] | undefined): number {
  let r = 0;
  if (edits) for (const e of edits) if (e.op === "rotate") r += e.v ?? 0;
  return ((r % 360) + 360) % 360;
}

export default function LibraryGrid() {
  const visible = useStore(selectVisible);
  const thumbSize = useStore((s) => s.thumbSize);
  const search = useStore((s) => s.search);
  const clearSearch = useStore((s) => s.clearSearch);
  const scrollTarget = useStore((s) => s.scrollTarget);
  const scanning = useStore((s) => s.scan.scanning);
  const snapshotLoaded = useStore((s) => s.snapshot != null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(800);
  const [resizing, setResizing] = useState(false);
  const topAnchor = useRef<{ photo: number; delta: number } | null>(null);
  const smooth = useRef<{ to: (y: number) => void; shift: (dy: number) => void } | null>(null);
  /** True while gliding to a clicked folder: the tree keeps that folder highlighted meanwhile. */
  const gliding = useRef(false);
  /** The folder a glide is heading for, so a mid-glide reload can re-aim at its new position. */
  const glideFolder = useRef<number | null>(null);
  const effects = useStore((s) => s.effects);
  const album = useStore(selectAlbum);
  const person = useStore(selectPerson);
  const project = useStore(selectProject);
  const peopleManager = useStore((s) => s.peopleManager != null);

  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setWidth(el.clientWidth));
    ro.observe(el);
    setWidth(el.clientWidth);
    return () => ro.disconnect();
  }, []);

  const cellMin = thumbSize + 34;
  const cols = Math.max(1, Math.floor((width - SIDE_PAD * 2) / cellMin));
  const cellW = (width - SIDE_PAD * 2) / cols;
  const cellH = thumbSize + 30;

  const { rows, offsets, ordered, rowOfPhoto, headOfFolder } = useMemo(() => {
    const rows: Row[] = [];
    const offsets: number[] = [];
    const ordered: number[] = [];
    const rowOfPhoto = new Map<number, number>();
    const headOfFolder = new Map<number, number>();
    let y = 0;
    const push = (r: Row) => {
      offsets.push(y);
      y += r.h;
      rows.push(r);
    };
    for (const { folder, photos } of visible) {
      headOfFolder.set(folder.id, rows.length);
      push({ kind: "head", folder, photos, h: HEAD_H });
      for (let i = 0; i < photos.length; i += cols) {
        const chunk = photos.slice(i, i + cols);
        for (const p of chunk) rowOfPhoto.set(p, rows.length);
        push({ kind: "thumbs", folderId: folder.id, photos: chunk, h: cellH + (i + cols >= photos.length ? 18 : 0) });
        ordered.push(...chunk);
      }
    }
    return { rows, offsets, ordered, rowOfPhoto, headOfFolder };
  }, [visible, cols, cellH]);

  const v = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: (i) => rows[i].h,
    overscan: 3,
  });

  useLayoutEffect(() => v.measure(), [rows]); // eslint-disable-line react-hooks/exhaustive-deps

  // Scanning reloads the library every second or so, and folders above the one on screen grow
  // as photos are found. Keep what the user is looking at in place: re-aim a glide at the
  // clicked folder's new position, otherwise pin the photo at the top of the view.
  const prevRows = useRef(rows);
  useLayoutEffect(() => {
    if (prevRows.current === rows) return;
    prevRows.current = rows;
    const el = scrollRef.current;
    if (!el) return;
    if (gliding.current && glideFolder.current != null) {
      const idx = headOfFolder.get(glideFolder.current);
      if (idx != null) {
        if (Math.abs(offsets[idx] - el.scrollTop) > el.clientHeight * 2) uiLog(`grid glide re-aimed at folder ${glideFolder.current}`);
        smooth.current?.to(offsets[idx]);
      }
      return;
    }
    const a = topAnchor.current;
    const idx = a ? rowOfPhoto.get(a.photo) : undefined;
    if (a && idx != null) {
      const top = Math.max(0, offsets[idx] - a.delta);
      if (Math.abs(el.scrollTop - top) > 1) {
        // A wheel glide in progress moves with the content, or its next frame would undo this.
        smooth.current?.shift(top - el.scrollTop);
        moveGrid(el, top, "kept in place after a refresh");
      }
    }
  }, [rows, offsets, rowOfPhoto, headOfFolder]);

  // Picasa's animated wheel scrolling, measured frame-by-frame from Picasa 3 with special effects
  // on: each notch moves ~117px, easing in from rest and gliding out (≈15% at 60ms, 54% at
  // 120ms, 90% at 280ms). A critically damped spring reproduces that curve; notches accumulate.
  // The same spring also carries folder-to-folder jumps (see scrollTarget below).
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    let target = 0;
    let pos = 0;
    let vel = 0;
    let raf = 0;
    let last = 0;
    const sync = () => {
      // Something else (jog bar, keys, slider) may have moved the grid since the last animation.
      if (!raf) {
        pos = el.scrollTop;
        target = pos;
        vel = 0;
        last = 0;
      }
    };
    const maxTop = () => el.scrollHeight - el.clientHeight;
    smooth.current = {
      to: (dest: number) => {
        sync();
        gliding.current = true;
        dest = Math.max(0, Math.min(maxTop(), dest));
        // Long hops pre-jump so the glide only ever covers about two screens, like Picasa's
        // fast scroll: you see motion and direction without waiting through every folder.
        const span = el.clientHeight * 2;
        if (Math.abs(dest - pos) > span) {
          pos = dest - Math.sign(dest - pos) * span;
          vel = 0;
          moveGrid(el, pos, "folder jump");
        }
        target = dest;
        if (!raf) raf = requestAnimationFrame(step);
      },
      shift: (dy: number) => {
        if (!raf) return;
        pos += dy;
        target += dy;
      },
    };
    const step = (t: number) => {
      const dt = last ? Math.min(0.032, (t - last) / 1000) : 1 / 60;
      last = t;
      const acc = WHEEL_OMEGA * WHEEL_OMEGA * (target - pos) - 2 * WHEEL_OMEGA * vel;
      vel += acc * dt;
      pos += vel * dt;
      if (Math.abs(target - pos) < 0.5 && Math.abs(vel) < 20) {
        el.scrollTop = target;
        raf = 0;
        vel = 0;
        gliding.current = false;
        return;
      }
      el.scrollTop = pos;
      raf = requestAnimationFrame(step);
    };
    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey || !useStore.getState().effects) return; // effects off: native scrolling
      e.preventDefault();
      const unit = e.deltaMode === 1 ? 40 : e.deltaMode === 2 ? el.clientHeight : 1;
      sync();
      gliding.current = false; // the user took over; let the tree follow again
      target = Math.max(0, Math.min(maxTop(), target + e.deltaY * unit * WHEEL_PX_PER_DELTA));
      if (!raf) raf = requestAnimationFrame(step);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      el.removeEventListener("wheel", onWheel);
      cancelAnimationFrame(raf);
      smooth.current = null;
    };
  }, []);

  // Delete: the other pictures ripple into their new places (FLIP, once the deleted ones are gone).
  // Undo / Redo: the pictures it brought back are shown (scrolled to if off-screen) and drop back
  // in or pop, as soon as they are on screen.
  const pendingFlip = useRef<FlipStart | null>(null);
  const arriving = useRef<{ ids: Set<number>; land: boolean; until: number; k: number } | null>(null);
  const [, setFlipTick] = useState(0);
  useEffect(() => {
    const start = (e: Event) => {
      pendingFlip.current = (e as CustomEvent<FlipStart>).detail;
      setFlipTick((n) => n + 1); // the grid may already show the reloaded library
    };
    reflowBus.addEventListener("reflow", start);
    return () => reflowBus.removeEventListener("reflow", start);
  }, []);
  useLayoutEffect(() => {
    const p = pendingFlip.current;
    const canvas = scrollRef.current?.querySelector(".grid-canvas");
    const el = scrollRef.current;
    if (p && canvas && el) {
      if (performance.now() - p.at > 4000) pendingFlip.current = null; // never settled: forget it
      else if (![...p.gone].some((id) => canvas.querySelector(`img[data-photo="${id}"]`))) {
        pendingFlip.current = null;
        let start = p;
        if (p.back?.size) {
          // Scroll to the first one brought back when it is out of view (then there is nothing to ripple).
          const first = [...p.back].map((id) => rowOfPhoto.get(id)).filter((r): r is number => r != null).sort((a, b) => a - b)[0];
          if (first != null) {
            const top = offsets[first];
            if (top < el.scrollTop || top + rows[first].h > el.scrollTop + el.clientHeight) {
              moveGrid(el, Math.max(0, top - (el.clientHeight - rows[first].h) / 2), "undo shows the picture");
              start = { ...p, cells: new Map(), heads: new Map() };
            }
          }
        }
        const moved = start.cells.size || start.heads.size ? flipGrid(canvas, start) : new Set<number>();
        if (p.back?.size && useStore.getState().effects) {
          arriving.current = { ids: new Set([...p.back].filter((id) => !moved.has(id))), land: !!p.land, until: performance.now() + 1500, k: 0 };
        }
      }
    }
    // Brought back by Undo: animate each as it appears (after a scroll, the rows render a moment later).
    const a = arriving.current;
    if (a && canvas) {
      if (performance.now() > a.until || !a.ids.size) arriving.current = null;
      else
        for (const id of [...a.ids]) {
          const cell = canvas.querySelector<HTMLElement>(`img[data-photo="${id}"]`)?.parentElement;
          if (!cell) continue;
          a.ids.delete(id);
          (a.land ? landIn : popIn)(cell, a.k++);
        }
    }
  });

  // Thumbnail-size slider: animate cells to their new size and keep the same photo at the top.
  const prevSize = useRef(thumbSize);
  useLayoutEffect(() => {
    if (prevSize.current === thumbSize) return;
    prevSize.current = thumbSize;
    setResizing(true);
    const a = topAnchor.current;
    const el = scrollRef.current;
    if (a && el) {
      const idx = rowOfPhoto.get(a.photo);
      if (idx != null) el.scrollTop = Math.max(0, offsets[idx] - a.delta);
    }
    const t = window.setTimeout(() => setResizing(false), RESIZE_ANIM_MS);
    return () => clearTimeout(t);
  }, [thumbSize, rowOfPhoto, offsets]);

  // Folder click glides to the folder (instant jump with special effects off); leaving the
  // editor reveals the photo if it is off-screen.
  useLayoutEffect(() => {
    if (!scrollTarget) return;
    const el = scrollRef.current;
    if (!el) return;
    if (scrollTarget.photoId != null && rowOfPhoto.has(scrollTarget.photoId)) {
      const idx = rowOfPhoto.get(scrollTarget.photoId)!;
      const top = offsets[idx];
      if (top < el.scrollTop || top + rows[idx].h > el.scrollTop + el.clientHeight) {
        moveGrid(el, Math.max(0, top - (el.clientHeight - rows[idx].h) / 2), "back from Edit view");
      }
      return;
    }
    const idx = headOfFolder.get(scrollTarget.folderId);
    if (idx == null) return;
    glideFolder.current = scrollTarget.folderId;
    if (useStore.getState().effects && smooth.current) smooth.current.to(offsets[idx]);
    else moveGrid(el, offsets[idx], "folder jump");
  }, [scrollTarget]); // eslint-disable-line react-hooks/exhaustive-deps

  // As the grid scrolls, the tree highlights whichever folder is at the top.
  const lastTop = useRef(0);
  const onScroll = useCallback(() => {
    const el = scrollRef.current;
    if (!el || !rows.length) return;
    if (Math.abs(el.scrollTop - lastTop.current) > el.clientHeight * 2 && performance.now() - movedAt > 150) {
      uiLog(`grid jumped (scrollbar, keys or not by Picaluma): ${Math.round(lastTop.current)} -> ${Math.round(el.scrollTop)}`);
    }
    lastTop.current = el.scrollTop;
    const top = el.scrollTop + 30;
    // Binary search the row under the top edge.
    let lo = 0;
    let hi = offsets.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (offsets[mid] <= top) lo = mid;
      else hi = mid - 1;
    }
    const r = rows[lo];
    const firstThumbRow = r.kind === "thumbs" ? lo : lo + 1 < rows.length ? lo + 1 : lo;
    const tr = rows[firstThumbRow];
    if (tr?.kind === "thumbs") topAnchor.current = { photo: tr.photos[0], delta: offsets[firstThumbRow] - el.scrollTop };
    if (gliding.current) return;
    // At the very end the last folders can't reach the top: a folder clicked down there (Hidden
    // Folders, say) stays highlighted while it's on screen, instead of the tree jumping away.
    const st = useStore.getState();
    const cur = st.currentFolderId != null ? headOfFolder.get(st.currentFolderId) : undefined;
    if (cur != null && el.scrollTop >= el.scrollHeight - el.clientHeight - 2 && offsets[cur] < el.scrollTop + el.clientHeight) return;
    st.setCurrentFolder(r.kind === "head" ? r.folder.id : r.folderId);
  }, [rows, offsets, headOfFolder]);

  useEffect(() => {
    const id = requestAnimationFrame(onScroll);
    return () => cancelAnimationFrame(id);
  }, [onScroll]);

  const onKeyDown = (e: React.KeyboardEvent) => {
    gliding.current = false;
    const s = useStore.getState();
    const cur = s.anchor != null ? ordered.indexOf(s.anchor) : -1;
    const move = (delta: number) => {
      e.preventDefault();
      const next = ordered[Math.max(0, Math.min(ordered.length - 1, (cur < 0 ? 0 : cur) + delta))];
      if (next == null) return;
      s.clickPhoto(next, { ctrl: false, shift: e.shiftKey }, ordered);
      const idx = rowOfPhoto.get(next);
      const el = scrollRef.current;
      if (idx != null && el) {
        const top = offsets[idx];
        if (top < el.scrollTop) el.scrollTop = top;
        else if (top + rows[idx].h > el.scrollTop + el.clientHeight) el.scrollTop = top + rows[idx].h - el.clientHeight;
      }
    };
    if (e.key === "ArrowRight") move(1);
    else if (e.key === "ArrowLeft") move(-1);
    else if (e.key === "ArrowDown") move(cols);
    else if (e.key === "ArrowUp") move(-cols);
    else if (e.key === "Enter" && s.anchor != null) openWithFlight(s.anchor);
    else if (e.key === "Home" && scrollRef.current) scrollRef.current.scrollTop = 0;
    else if (e.key === "End" && scrollRef.current) scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    else if (mod(e) && e.key.toLowerCase() === "a") {
      e.preventDefault();
      const f = visible.find((x) => x.folder.id === s.currentFolderId);
      if (f) s.selectOnly(f.photos);
    }
  };

  const items = v.getVirtualItems();
  const children: React.ReactNode[] = [];
  for (const item of items) {
    const r = rows[item.index];
    if (r.kind === "head") {
      children.push(<FolderHead key={`f${r.folder.id}`} folder={r.folder} photos={r.photos} top={item.start} />);
      continue;
    }
    r.photos.forEach((id, j) =>
      children.push(<Thumb key={id} id={id} x={SIDE_PAD + j * cellW} y={item.start} w={cellW} h={cellH} ordered={ordered} />),
    );
  }

  return (
    <div className="gridwrap">
      {peopleManager && <PeopleManager />}
      <ImportView />
      {project && (
        <div className="album-banner">
          <button onClick={() => useStore.getState().openProject(null)}>Back to Folders</button>
          <span>
            {project.kind === "movie" ? "Movie" : "Collage"}: {project.name} — made from {project.photos.length.toLocaleString()} pictures
          </span>
          <button onClick={() => remakeProject(project)}>Make Again</button>
        </div>
      )}
      {person && (
        <div className="album-banner">
          <button onClick={() => useStore.getState().openPerson(null)}>Back to Folders</button>
          <span>
            {person.name} — {person.photos.length.toLocaleString()} pictures
          </span>
          {person.suggestions > 0 && (
            <button onClick={() => useStore.getState().setPeopleManager({ tab: "suggestions", person: person.id })}>
              Review {person.suggestions.toLocaleString()} suggestions
            </button>
          )}
        </div>
      )}
      {album && (
        <div className="album-banner">
          <button onClick={() => useStore.getState().openAlbum(null)}>Back to Folders</button>
          <span>
            Album: {album.name} — {album.photos.length.toLocaleString()} pictures
          </span>
        </div>
      )}
      <DupBanner count={ordered.length} />
      {search && (
        <div className="search-banner">
          <button onClick={clearSearch}>Back to View All</button>
          <span>
            Displaying {ordered.length.toLocaleString()} pictures in {visible.length.toLocaleString()} albums ({search.seconds.toFixed(3)} seconds)
          </span>
        </div>
      )}
      <div className="grid-body" onPointerDownCapture={() => (gliding.current = false)}>
        <div className="grid-scroll" ref={scrollRef} onScroll={onScroll} tabIndex={0} onKeyDown={onKeyDown}>
          <div className={`grid-canvas${resizing && effects ? " resizing" : ""}`} style={{ height: v.getTotalSize() }}>
            {children}
          </div>
          {snapshotLoaded && rows.length === 0 && (
            <div className="grid-empty">
              {search ? (
                <span>No pictures match your search.</span>
              ) : scanning ? (
                <>
                  <div className="spinner" />
                  <span>Scanning your folders for pictures…</span>
                </>
              ) : (
                <span>No pictures yet — use Import or Tools › Folder Manager to add folders.</span>
              )}
            </div>
          )}
        </div>
        <JogScrollbar target={scrollRef} rowHeight={cellH} />
      </div>
    </div>
  );
}

function openWithFlight(id: number) {
  const s = useStore.getState();
  const img = document.querySelector(`.grid-scroll img[data-photo="${id}"]`) as HTMLImageElement | null;
  if (img && img.complete && img.naturalWidth) {
    const r = img.getBoundingClientRect();
    const rendered = render(s.edits.get(id) ?? []);
    s.openEditor(id, { photoId: id, src: img.src, from: { x: r.left, y: r.top, w: r.width, h: r.height }, filter: rendered.filter, rotate: rendered.rotate });
  } else {
    s.openEditor(id);
  }
}

const FolderHead = memo(function FolderHead({ folder, photos, top }: { folder: Folder; photos: number[]; top: number }) {
  const startSlideshow = useStore((s) => s.startSlideshow);
  const toggleStar = useStore((s) => s.toggleStar);
  const setDesc = useStore((s) => s.setFolderDescription);
  const person = useStore((s) => (isPersonId(folder.id) ? s.snapshot?.people?.find((p) => p.id === PERSON_BASE - folder.id) : undefined));
  const [desc, setLocal] = useState(folder.description);
  useEffect(() => setLocal(folder.description), [folder.description]);

  const range =
    folder.dateMin && folder.dateMax && fmtDate(folder.dateMin) !== fmtDate(folder.dateMax)
      ? fmtDate(folder.dateMin)
      : fmtDate(folder.dateMax || folder.dateMin);

  return (
    <div
      className="folder-head"
      data-folder={folder.id}
      style={{ top, height: HEAD_H - 6 }}
      onContextMenu={(e) => {
        e.preventDefault();
        useStore.getState().openContextMenu({ x: e.clientX, y: e.clientY, kind: "folder", folderId: folder.id });
      }}
    >
      <div className="title-row">
        {person?.cover != null ? <img className="face-ico head" src={faceUrl(person.cover)} alt="" /> : <FolderIcon size={34} />}
        <div style={{ minWidth: 0 }}>
          <h2 title={person ? person.name : `${folder.path}\nDouble-click for Folder Properties`} onDoubleClick={(e) => isPlainDoubleClick(e) && useStore.getState().setFolderProps(folder.id)}>
            {folder.name}
          </h2>
          <div className="date" onDoubleClick={(e) => isPlainDoubleClick(e) && useStore.getState().setFolderProps(folder.id)}>
            {person ? `${person.photos.length.toLocaleString()} pictures` : folder.place ? `${range} · ${folder.place}` : range}
          </div>
        </div>
      </div>
      <div className="actions">
        <button className="tbtn icon sq" title="Play fullscreen slideshow" onClick={() => startSlideshow(photos)}>
          <PlayIcon />
        </button>
        <button className="tbtn icon sq" title="Create a picture collage" disabled={photos.length < 2} onClick={() => useStore.getState().setCollage(photos)}>
          <CollageIcon />
        </button>
        <button className="tbtn icon sq" title="Make a movie of this folder" onClick={() => useStore.getState().setMovie(photos)}>
          <MovieIcon />
        </button>
        <button className="tbtn icon sq" title="Star all photos in this folder" onClick={() => toggleStar(photos)}>
          <StarIcon />
        </button>
        <button className="tbtn icon sq" title="Export this folder with edits applied" onClick={() => exportPhotos(photos)}>
          <SaveIcon />
        </button>
      </div>
      {!person && !isProjectId(folder.id) && <input
        className="desc"
        data-desc={folder.id}
        value={desc}
        placeholder="Add a description"
        onChange={(e) => setLocal(e.target.value)}
        onBlur={() => desc !== folder.description && setDesc(folder.id, desc)}
        onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
      />}
    </div>
  );
});

const Thumb = memo(function Thumb({ id, x, y, w, h, ordered }: { id: number; x: number; y: number; w: number; h: number; ordered: number[] }) {
  const selected = useStore((s) => s.selected.has(id));
  const starred = useStore((s) => s.starred.has(id));
  const geo = useStore((s) => s.geotagged.has(id));
  const xmp = useStore((s) => s.xmpTagged.has(id));
  const video = useStore((s) => s.videos.has(id));
  const pdf = useStore((s) => s.pdfs.has(id));
  const office = useStore((s) => s.office.get(id));
  const audio = useStore((s) => s.audio.get(id));
  const hidden = useStore((s) => s.hidden.has(id));
  const caption = useThumbCaption(id);
  const clickPhoto = useStore((s) => s.clickPhoto);
  const [loaded, setLoaded] = useState(() => loadedThumbs.has(id));
  const { src, style, baked, waiting, cropped } = useThumbImage(id);
  // Natural size of the shown (baked) picture; a cropped one is scaled up to the cell's longer fit.
  const [nat, setNat] = useState<{ src: string; w: number; h: number } | null>(null);
  let fit: CSSProperties | undefined;
  if (cropped && baked && nat && nat.src === src && nat.w > 0 && nat.h > 0) {
    const bw = Math.max(1, w - 22);
    const bh = Math.max(1, h - 22);
    const s = Math.min(bw / nat.w, bh / nat.h);
    fit = { width: Math.round(nat.w * s), height: Math.round(nat.h * s), maxWidth: "none", maxHeight: "none" };
  }
  // The star and the map pin sit inside the picture's bottom corners: measure where the picture is.
  const imgRef = useRef<HTMLImageElement>(null);
  const [shown, setShown] = useState<{ w: number; h: number } | null>(null);
  const measure = () => {
    const img = imgRef.current;
    if (!img || !img.complete || !img.naturalWidth || waiting) return setShown(null);
    let bw = img.offsetWidth;
    let bh = img.offsetHeight;
    if (/rotate\((90|270|-90)deg\)/.test(String(style?.transform ?? ""))) [bw, bh] = [bh, bw];
    setShown((old) => (bw && bh ? (old && old.w === bw && old.h === bh ? old : { w: bw, h: bh }) : null));
  };
  useLayoutEffect(measure, [src, w, h, loaded, waiting, fit?.width, fit?.height, style?.transform]); // eslint-disable-line react-hooks/exhaustive-deps
  const corner = shown ? { x: Math.max(4, (w - shown.w) / 2 + 6), y: Math.max(4, (h - shown.h) / 2 + 6) } : null;
  // Rotating (and its Undo / Redo) turns the picture. A rendered thumbnail (a crop, pixel effects)
  // is drawn again for the new rotation: until it is, the old one turns and stays turned.
  const rot = useStore((s) => rotationOf(s.edits.get(id)));
  const lastRot = useRef(rot);
  const lastSrc = useRef(src);
  const hold = useRef<{ anim: Animation; src: string; turn: number; k: number } | null>(null);
  useLayoutEffect(() => {
    const img = imgRef.current;
    const before = lastSrc.current;
    lastSrc.current = src;
    if (hold.current && (src !== hold.current.src || !baked)) {
      hold.current.anim.cancel();
      hold.current = null;
    }
    if (rot === lastRot.current) return;
    const turn = turnBetween(lastRot.current, rot);
    lastRot.current = rot;
    if (!img || !src || waiting || !turn) return;
    if (!(baked && src === before)) return turnIn(img, turn);
    // The old rendering is still up.
    const from = hold.current?.turn ?? 0;
    const fromK = hold.current?.k ?? 1;
    hold.current?.anim.cancel();
    const to = from + turn;
    const swap = Math.abs(to) % 180 === 90;
    // Turned sideways, it must still fit its cell.
    const k = swap ? Math.min(1, (w - 22) / Math.max(1, img.offsetHeight), (h - 22) / Math.max(1, img.offsetWidth)) : 1;
    const ms = useStore.getState().effects ? 230 : 0;
    const anim = img.animate(
      [
        { rotate: `${from}deg`, scale: `${fromK}` },
        { rotate: `${to}deg`, scale: `${k}` },
      ],
      { duration: ms, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)", fill: "forwards" },
    );
    hold.current = { anim, src, turn: to, k };
  }, [rot, src, waiting, baked]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div
      className={`cell${selected ? " sel" : ""}${hidden ? " hidden-pic" : ""}`}
      style={{ width: w, height: h, transform: `translate(${x}px, ${y}px)` }}
      onMouseDown={(e) => {
        // On a Mac, Control-click is a right-click (its menu opens from onContextMenu); ⌘ adds to
        // the selection.
        if (e.button !== 0 || (isMac && e.ctrlKey)) return;
        const mods = { ctrl: e.ctrlKey || e.metaKey, shift: e.shiftKey };
        // Pressing on a selected picture may start dragging the whole selection (Ctrl held: a
        // copy); the click itself counts only on release, if no drag happened.
        if (selected && !mods.shift) {
          startPhotoDrag(e, id, () => clickPhoto(id, mods, ordered));
        } else {
          clickPhoto(id, mods, ordered);
          startPhotoDrag(e, id);
        }
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        if (!useStore.getState().selected.has(id)) clickPhoto(id, { ctrl: false, shift: false }, ordered);
        useStore.getState().openContextMenu({ x: e.clientX, y: e.clientY, kind: "photo" });
      }}
      onDoubleClick={() => openWithFlight(id)}
    >
      <img
        ref={imgRef}
        data-photo={id}
        src={src}
        className={loaded && !waiting ? "" : "loading"}
        decoding="async"
        draggable={false}
        style={fit ? { ...style, ...fit } : style}
        onLoad={(e) => {
          const img = e.currentTarget;
          if (!baked) aspectCache.set(id, img.naturalWidth / img.naturalHeight);
          else setNat({ src: img.src, w: img.naturalWidth, h: img.naturalHeight });
          loadedThumbs.add(id);
          setLoaded(true);
          measure();
        }}
        alt=""
      />
      {video && (
        <span className="play-badge">
          <svg viewBox="0 0 24 24" width="12" height="12">
            <path d="M8 5v14l11-7z" fill="#fff" />
          </svg>
        </span>
      )}
      {(pdf || office != null) && (
        <span className={`pdf-badge${office != null ? ` office-${office}` : ""}`} style={corner ? { right: corner.x, top: corner.y } : undefined}>
          {office != null ? OFFICE_BADGE[office] : "PDF"}
        </span>
      )}
      {audio != null && (
        <span className={`pdf-badge audio-${audio}`} style={corner ? { right: corner.x, top: corner.y } : undefined}>
          {AUDIO_BADGE[audio]}
        </span>
      )}
      {caption && (
        <span className="thumb-caption" title={caption}>
          {caption}
        </span>
      )}
      {starred && <StarIcon size={18} className="star" style={corner ? { left: corner.x, bottom: corner.y } : undefined} />}
      {(geo || xmp) && (
        <span className="badges" style={corner ? { right: corner.x, bottom: corner.y } : undefined}>
          {xmp && <TagBadgeIcon size={18} />}
          {geo && <PinIcon size={18} />}
        </span>
      )}
    </div>
  );
});

/** Tools › Show Duplicate Files: what is shown, and where the selected picture's copies are. */
function DupBanner({ count }: { count: number }) {
  const sets = useStore((s) => s.dupGroups);
  const kind = useStore((s) => s.dupKind);
  const selected = useStore((s) => s.selected);
  if (!sets) return null;
  const one = selected.size === 1 ? [...selected][0] : null;
  const set = one != null ? sets.find((g) => g.includes(one)) : undefined;
  const s = useStore.getState();
  const where = (id: number) => s.folderById.get(s.folderOfPhoto.get(id) ?? -1)?.name ?? "?";
  return (
    <div className="search-banner">
      <button onClick={() => useStore.getState().setDupGroups(null)}>Back to View All</button>
      <span>
        {set
          ? `${set.length} ${kind === "similar" ? "look-alikes" : "copies"} — also in: ${set
              .filter((id) => id !== one)
              .map(where)
              .join(", ")}`
          : `${kind === "similar" ? "Similar pictures" : "Duplicate files"}: ${plural(count, "picture")} in ${plural(sets.length, "set")}. Select a picture to see where the others are.`}
      </span>
    </div>
  );
}
