import { CSSProperties, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { Folder } from "../api";
import { useThumbImage } from "../editedThumbs";
import { fmtDate } from "../format";
import { selectAlbum, selectVisible, useStore } from "../store";
import { FolderIcon, PinIcon, StarIcon } from "../components/Icons";

type Row = { kind: "head"; folder: Folder; count: number } | { kind: "thumbs"; folder: number; photos: number[] };

const HEAD_H = 58;
const PAD = 6;
const HOLD_MS = 380;
const COLS_KEY = "picaluma.mobileCols";
/** Rows kept ready beyond the screen, so a fast flick doesn't outrun the thumbnails. */
const OVERSCAN = 10;

/** A page can only be so tall (16 million pixels in some browsers; half a million pictures need
 *  more), so the page holds this much of the library at a time and moves on when scrolling rests. */
const STRETCH = 6_000_000;
/** Closer than this to an end of the stretch, it moves. */
const NEAR_END = 1_000_000;

/** Thumbnails that have been shown once (with their shape) come back without fading in. */
const shown = new Map<number, number>();
/** Space around a picture in its cell (mobile.css: 8 px in all). */
const EDGE = 4;

const phoneCols = () => Number(localStorage.getItem(COLS_KEY)) || 3;

export default function MobileGrid() {
  const visible = useStore(selectVisible);
  const album = useStore(selectAlbum);
  const target = useStore((s) => s.scrollTarget);
  const loaded = useStore((s) => s.snapshot != null && s.snapshot.folders.length > 0);
  const scroll = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  /** Columns on a phone held upright; wider screens get more of the same size. */
  const [base, setBase] = useState(phoneCols);

  useLayoutEffect(() => {
    const el = scroll.current!;
    const ro = new ResizeObserver(() => setWidth(el.clientWidth));
    ro.observe(el);
    setWidth(el.clientWidth);
    return () => ro.disconnect();
  }, []);

  const cols = Math.max(base, Math.round((width / 390) * base));
  const cell = width ? Math.floor((width - PAD * 2) / cols) : 0;

  const { rows, tops, starts, rowOf } = useMemo(() => {
    const rows: Row[] = [];
    const starts = new Map<number, number>();
    const rowOf = new Map<number, number>();
    if (cell) {
      for (const { folder, photos } of visible) {
        starts.set(folder.id, rows.length);
        rows.push({ kind: "head", folder, count: photos.length });
        for (let i = 0; i < photos.length; i += cols) {
          const part = photos.slice(i, i + cols);
          for (const p of part) rowOf.set(p, rows.length);
          rows.push({ kind: "thumbs", folder: folder.id, photos: part });
        }
      }
    }
    const tops = new Float64Array(rows.length + 1);
    rows.forEach((r, i) => (tops[i + 1] = tops[i] + (r.kind === "head" ? HEAD_H : cell)));
    return { rows, tops, starts, rowOf };
  }, [visible, cols, cell]);

  /** The stretch's first row. */
  const [from, setFrom] = useState(0);
  const most = cell ? Math.ceil(STRETCH / cell) : 0;
  const start = Math.max(0, Math.min(from, rows.length - most));
  const part = useMemo(() => rows.slice(start, start + most), [rows, start, most]);
  // The row's place in the whole library, so rows on screen stay when the stretch moves. A new
  // function also makes the virtualizer lay the rows out again.
  const getItemKey = useCallback((i: number) => start + i, [part, start, cell]); // eslint-disable-line react-hooks/exhaustive-deps
  const v = useVirtualizer({
    count: part.length,
    getItemKey,
    getScrollElement: () => scroll.current,
    estimateSize: (i) => (part[i].kind === "head" ? HEAD_H : cell),
    overscan: OVERSCAN,
  });

  /** Where to be once the page holds the right stretch. */
  const wanted = useRef<number | null>(null);
  // Known already while drawing: waiting for the scroll event would leave a blank frame.
  if (wanted.current != null) v.scrollOffset = wanted.current - tops[start];

  const now = useRef({ rows, tops, start, most });
  now.current = { rows, tops, start, most };
  /** Goes to a height in the whole library, moving the stretch when it isn't inside. */
  const goTo = useCallback((y: number) => {
    const { rows, tops, start, most } = now.current;
    const el = scroll.current!;
    const last = Math.min(rows.length, start + most);
    const top = Math.max(0, Math.min(y, tops[rows.length] - el.clientHeight));
    const roomAbove = start === 0 || top - tops[start] > NEAR_END;
    const roomBelow = last === rows.length || tops[last] - top > NEAR_END;
    if (roomAbove && roomBelow) {
      el.scrollTop = top - tops[start];
      return;
    }
    wanted.current = top;
    setFrom(Math.max(0, Math.min(rowAt(tops, top) - Math.floor(most / 2), rows.length - most)));
  }, []);

  // Another cell size keeps the picture at the top in its place.
  const topPhoto = useRef<number | null>(null);
  const lastCell = useRef(cell);
  useLayoutEffect(() => {
    if (wanted.current != null) {
      scroll.current!.scrollTop = wanted.current - tops[start];
      wanted.current = null;
    } else if (lastCell.current !== cell && topPhoto.current != null) {
      const at = rowOf.get(topPhoto.current);
      if (at != null) goTo(tops[at]);
    }
    lastCell.current = cell;
  }, [part]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const el = scroll.current!;
    let rest: number | undefined;
    const moved = () => {
      clearTimeout(rest);
      rest = window.setTimeout(() => goTo(now.current.tops[now.current.start] + el.scrollTop), 160);
    };
    el.addEventListener("scroll", moved, { passive: true });
    return () => {
      clearTimeout(rest);
      el.removeEventListener("scroll", moved);
    };
  }, [goTo]);

  // Another folder order starts at its top.
  const order = useStore((s) => `${s.folderSort} ${s.sortReverse}`);
  const lastOrder = useRef(order);
  useLayoutEffect(() => {
    if (lastOrder.current !== order) goTo(0);
    lastOrder.current = order;
  }, [order, goTo]);

  // A folder picked in the drawer, or the picture the viewer closed on.
  const done = useRef(0);
  useEffect(() => {
    if (!target || target.nonce === done.current || !rows.length) return;
    const at = target.photoId != null ? rowOf.get(target.photoId) : starts.get(target.folderId);
    if (at == null) return;
    done.current = target.nonce;
    const y = tops[start] + scroll.current!.scrollTop;
    const inView = tops[at] >= y && tops[at + 1] <= y + scroll.current!.clientHeight;
    if (target.photoId == null) goTo(tops[at]);
    else if (!inView) goTo(tops[at] - scroll.current!.clientHeight / 2 + cell / 2);
  }, [target, rows]); // eslint-disable-line react-hooks/exhaustive-deps

  const items = v.getVirtualItems();
  const top = v.scrollOffset ?? 0;
  const first = part[items.find((i) => i.end > top + 1)?.index ?? 0];
  const here = first ? (first.kind === "head" ? first.folder.id : first.folder) : null;
  // Not while the cells change size: this drawing still has the old height.
  if (first?.kind === "thumbs" && lastCell.current === cell) topPhoto.current = first.photos[0];
  // The drawer highlights the folder on screen, once the scrolling rests.
  useEffect(() => {
    if (here == null) return;
    const t = window.setTimeout(() => useStore.getState().setCurrentFolder(here), 150);
    return () => clearTimeout(t);
  }, [here]);

  usePinch(scroll, base, (n) => {
    localStorage.setItem(COLS_KEY, String(n));
    setBase(n);
  });

  return (
    <div className="m-gridwrap">
      {album && (
        <div className="m-album">
          <button onClick={() => useStore.getState().openAlbum(null)}>Back to Folders</button>
          <span>{album.name}</span>
        </div>
      )}
      <div className="m-grid" ref={scroll}>
        <div style={{ height: v.getTotalSize(), position: "relative" }}>
          {items.map((it) => {
            const r = part[it.index];
            if (!r) return null;
            return (
              <div key={it.key} className="m-line" style={{ transform: `translateY(${it.start}px)`, height: it.size }}>
                {r.kind === "head" ? <Head folder={r.folder} count={r.count} /> : r.photos.map((id) => <Thumb key={id} id={id} size={cell} />)}
              </div>
            );
          })}
        </div>
        {loaded && !rows.length && cell > 0 && <div className="m-none">No pictures match.</div>}
      </div>
      <Scrubber target={scroll} above={tops[start]} total={tops[rows.length]} goTo={goTo} label={() => useStore.getState().folderById.get(here ?? -1)?.name ?? ""} />
    </div>
  );
}

const Head = memo(function Head({ folder, count }: { folder: Folder; count: number }) {
  const from = fmtDate(folder.dateMin);
  const to = fmtDate(folder.dateMax);
  return (
    <div className="m-head">
      <FolderIcon size={26} />
      <div>
        <h2>{folder.name}</h2>
        <p>
          {from && from !== to ? `${from} – ${to}` : to} · {count.toLocaleString()}
        </p>
      </div>
    </div>
  );
});

const STAR = 1;
const MOVIE = 2;
const PLACE = 4;
const SELECTED = 8;
const SOUND = 16;

const Thumb = memo(function Thumb({ id, size }: { id: number; size: number }) {
  // One subscription per picture, not one per badge: a flick mounts hundreds of these.
  const flags = useStore(
    (s) =>
      (s.starred.has(id) ? STAR : 0) | (s.videos.has(id) ? MOVIE : 0) | (s.geotagged.has(id) ? PLACE : 0) | (s.selected.has(id) ? SELECTED : 0) | (s.audio.has(id) ? SOUND : 0),
  );
  const { src, style, waiting } = useThumbImage(id);
  const [state, setState] = useState<"" | "loading" | "failed">(() => (shown.has(id) ? "" : "loading"));
  const press = useHold(id);
  // The star and the map pin sit inside the picture's corners, whatever its shape.
  const room = size - EDGE * 2;
  let shape = shown.get(id) ?? 1;
  if (/rotate\(-?(90|270)deg\)/.test(String(style?.transform ?? ""))) shape = 1 / shape;
  const inX = EDGE + 4 + (room - Math.min(room, room * shape)) / 2;
  const inY = EDGE + 4 + (room - Math.min(room, room / shape)) / 2;
  return (
    <div className={`m-cell${flags & SELECTED ? " sel" : ""}`} style={{ width: size, height: size }} data-cell={id} {...press}>
      {state !== "failed" && (
        <img
          src={src}
          className={state || waiting ? "loading" : ""}
          style={style as CSSProperties}
          decoding="async"
          draggable={false}
          alt=""
          onLoad={(e) => {
            shown.set(id, e.currentTarget.naturalWidth / e.currentTarget.naturalHeight || 1);
            setState("");
          }}
          onError={() => setState("failed")}
        />
      )}
      {state === "failed" && <span className="m-blank" />}
      {!!(flags & (MOVIE | SOUND)) && <span className="play-badge">▶</span>}
      {!!(flags & STAR) && <StarIcon size={16} className="m-star" style={{ left: inX, bottom: inY }} />}
      {!!(flags & PLACE) && <PinIcon size={14} className="m-pin" style={{ right: inX, bottom: inY }} />}
      {!!(flags & SELECTED) && <span className="m-tick">✓</span>}
    </div>
  );
});

/** The row at a height. */
function rowAt(tops: Float64Array, y: number) {
  let lo = 0;
  let hi = tops.length - 2;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (tops[mid] <= y) lo = mid;
    else hi = mid - 1;
  }
  return Math.max(0, lo);
}

/** Tap opens (or, while selecting, adds); holding starts selecting. */
function useHold(id: number) {
  const timer = useRef<number>();
  const held = useRef(false);
  const cancel = useCallback(() => clearTimeout(timer.current), []);
  useEffect(() => cancel, [cancel]);
  return {
    onTouchStart: (e: React.TouchEvent) => {
      held.current = false;
      cancel();
      if (e.touches.length > 1) return;
      timer.current = window.setTimeout(() => {
        held.current = true;
        useStore.getState().clickPhoto(id, { ctrl: true, shift: false }, []);
      }, HOLD_MS);
    },
    onTouchMove: cancel,
    onTouchEnd: cancel,
    onTouchCancel: cancel,
    onClick: () => {
      if (held.current) return void (held.current = false);
      const s = useStore.getState();
      if (s.selected.size) s.clickPhoto(id, { ctrl: true, shift: false }, []);
      else s.openEditor(id);
    },
  };
}

/** Pinching changes how many pictures fit across. */
function usePinch(ref: React.RefObject<HTMLDivElement>, cols: number, set: (n: number) => void) {
  const now = useRef({ cols, set });
  now.current = { cols, set };
  useEffect(() => {
    const el = ref.current!;
    let from = 0;
    let start = 0;
    const gap = (t: TouchList) => Math.hypot(t[0].clientX - t[1].clientX, t[0].clientY - t[1].clientY);
    const down = (e: TouchEvent) => {
      if (e.touches.length !== 2) return;
      from = gap(e.touches);
      start = now.current.cols;
    };
    const move = (e: TouchEvent) => {
      if (e.touches.length !== 2 || !from) return;
      e.preventDefault();
      const n = Math.max(2, Math.min(8, Math.round((start * from) / gap(e.touches))));
      if (n !== now.current.cols) now.current.set(n);
    };
    const up = () => (from = 0);
    el.addEventListener("touchstart", down, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", up);
    return () => {
      el.removeEventListener("touchstart", down);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", up);
    };
  }, [ref]);
}

/** Drag handle on the right edge: any month of a big library in one movement. */
function Scrubber({ target, above, total, goTo, label }: { target: React.RefObject<HTMLDivElement>; above: number; total: number; goTo: (y: number) => void; label: () => string }) {
  const [drag, setDrag] = useState(false);
  const [on, setOn] = useState(false);
  const knob = useRef<HTMLDivElement>(null);
  const hide = useRef<number>();
  const place = useCallback(() => {
    const el = target.current;
    if (!el || !knob.current) return;
    const room = total - el.clientHeight;
    const y = room > 0 ? ((above + el.scrollTop) / room) * (el.clientHeight - 56) : 0;
    knob.current.style.transform = `translateY(${Math.max(0, Math.min(el.clientHeight - 56, y))}px)`;
  }, [target, above, total]);
  useEffect(() => {
    const el = target.current!;
    const move = () => {
      place();
      setOn(true);
      clearTimeout(hide.current);
      hide.current = window.setTimeout(() => setOn(false), 1200);
    };
    el.addEventListener("scroll", move, { passive: true });
    return () => el.removeEventListener("scroll", move);
  }, [target, place]);
  useEffect(place, [place]);
  const el = target.current;
  if (!el || total < el.clientHeight * 3) return null;
  const go = (e: React.TouchEvent) => {
    const box = el.getBoundingClientRect();
    const f = (e.touches[0].clientY - box.top - 28) / (box.height - 56);
    goTo(Math.max(0, Math.min(1, f)) * (total - el.clientHeight));
  };
  return (
    <div
      ref={knob}
      className={`m-knob${on || drag ? " on" : ""}`}
      onTouchStart={() => setDrag(true)}
      onTouchMove={go}
      onTouchEnd={() => setDrag(false)}
      onTouchCancel={() => setDrag(false)}
    >
      {drag && <span>{label()}</span>}
      <i />
    </div>
  );
}
