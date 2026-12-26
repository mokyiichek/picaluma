import { CSSProperties, memo, MutableRefObject, ReactNode, RefObject, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useThumbImage } from "../editedThumbs";
import { useStore, VisibleFolder } from "../store";
import { grid, last, Seq, Source, useGroups, useNav } from "./nav";
import { PlayGlyph, StarGlyph, TickGlyph } from "./icons";

/** Pictures across an upright phone, from closest to furthest; wider screens get more. */
const LEVELS = [2, 3, 4, 6, 9];
const LEVEL_KEY = "picaluma.mobileCols";
const GAP = 2;
const HEAD = 56;
const HOLD_MS = 360;
const SETTLE_MS = 260;
/** A page can only be so tall (16 million pixels in some browsers; half a million pictures need
 *  more), so the page holds this much of the library at a time and moves on when scrolling rests. */
const STRETCH = 6_000_000;
const NEAR_END = 1_000_000;
/** The drawn rows change only every so many pixels of scrolling. */
const STEP = 240;

/** Thumbnails shown once come back without fading in. */
const shown = new Set<number>();

const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));
const colsAt = (level: number, width: number) => Math.max(level, Math.round((width / 390) * level));
const cellAt = (level: number, width: number) => (width - GAP * (colsAt(level, width) - 1)) / colsAt(level, width);

/** Where everything is, worked out per folder, so half a million pictures cost nothing. */
interface Layout {
  groups: VisibleFolder[];
  cols: number;
  cell: number;
  /** Each folder's top, and the end of the last one. */
  tops: Float64Array;
  heads: Heads;
  total: number;
}

function layOut(groups: VisibleFolder[], level: number, width: number, lead: number, foot: number, heads: Heads): Layout {
  const cols = colsAt(level, width);
  const cell = cellAt(level, width);
  const tops = new Float64Array(groups.length + 1);
  tops[0] = lead;
  groups.forEach((g, i) => (tops[i + 1] = tops[i] + headOf(heads, i) + Math.ceil(g.photos.length / cols) * (cell + GAP)));
  return { groups, cols, cell, tops, heads, total: tops[groups.length] + foot };
}

/** Folder names between the pictures; "rest": the bar at the top already names the first. */
type Heads = "all" | "rest" | "none";
const headOf = (heads: Heads, g: number) => (heads === "all" || (heads === "rest" && g > 0) ? HEAD : 0);

const place = (l: Layout, g: number, i: number) => ({
  x: (i % l.cols) * (l.cell + GAP),
  y: l.tops[g] + headOf(l.heads, g) + Math.floor(i / l.cols) * (l.cell + GAP),
});

/** The picture at (or nearest to) a point, and where in it the point is. */
function hit(l: Layout, x: number, y: number) {
  const g = last(l.tops, y);
  const step = l.cell + GAP;
  const rows = Math.ceil(l.groups[g].photos.length / l.cols);
  const row = clamp(Math.floor((y - l.tops[g] - headOf(l.heads, g)) / step), 0, rows - 1);
  const i = Math.min(row * l.cols + clamp(Math.floor(x / step), 0, l.cols - 1), l.groups[g].photos.length - 1);
  const p = place(l, g, i);
  return { g, i, fx: (x - p.x) / l.cell, fy: (y - p.y) / l.cell };
}

interface View {
  level: number;
  /** The library height the page starts at. */
  base: number;
  /** The library height the rows are drawn around. */
  at: number;
  /** The library height the drawn rows hang from. */
  win: number;
}

const savedLevel = () => {
  const n = Number(localStorage.getItem(LEVEL_KEY)) || 3;
  return LEVELS.reduce((a, b) => (Math.abs(b - n) < Math.abs(a - n) ? b : a));
};

export default memo(function PhotoGrid({
  source,
  lead,
  foot,
  heads = "none",
  active,
  onHere,
  empty,
}: {
  source: Source;
  /** Room for the bars above and below the pictures. */
  lead: number;
  foot: number;
  heads?: Heads;
  active: boolean;
  onHere?: (g: VisibleFolder | undefined) => void;
  empty?: ReactNode;
}) {
  const groups = useGroups(source);
  const box = useRef<HTMLDivElement>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const win = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [view, setView] = useState<View>(() => ({ level: savedLevel(), base: 0, at: 0, win: 0 }));

  useLayoutEffect(() => {
    const el = box.current!;
    const measure = () => el.clientWidth && setSize((s) => (s.w === el.clientWidth && s.h === el.clientHeight ? s : { w: el.clientWidth, h: el.clientHeight }));
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    measure();
    return () => ro.disconnect();
  }, []);

  const layout = useMemo(() => layOut(groups, view.level, size.w || 390, lead, foot, heads), [groups, view.level, size.w, lead, foot, heads]);
  const seq = useMemo(() => new Seq(groups), [groups]);
  const now = useRef({ layout, view, size, seq, lead, foot, heads });
  now.current = { layout, view, size, seq, lead, foot, heads };

  /** The library height to scroll to once the page is drawn. */
  const want = useRef<number | null>(null);
  const zooming = useRef(false);
  /** The picture at the top, kept in its place when pictures arrive or the phone turns. */
  const topmost = useRef<{ id: number; folder: number; off: number } | null>(null);

  const libY = () => now.current.view.base + box.current!.scrollTop;

  /** The page, rows and scroll place for a library height. */
  const viewAt = useCallback((y: number, l: Layout, level: number, fresh = false): View => {
    const { view, size } = now.current;
    want.current = clamp(y, 0, Math.max(0, l.total - size.h));
    let base = Math.min(view.base, Math.max(0, l.total - STRETCH));
    const above = want.current - base;
    const page = Math.min(l.total - base, STRETCH);
    if (above < 0 || above > page - size.h || (base > 0 && above < NEAR_END) || (base + page < l.total && page - above < NEAR_END)) {
      base = clamp(Math.round(want.current - STRETCH / 2), 0, Math.max(0, l.total - STRETCH));
    }
    return { level, base, at: Math.floor(want.current / STEP) * STEP, win: fresh ? want.current : view.win };
  }, []);
  const goTo = useCallback((y: number) => setView(viewAt(y, now.current.layout, now.current.view.level)), [viewAt]);

  useLayoutEffect(() => {
    if (want.current == null) return;
    box.current!.scrollTop = want.current - view.base;
    want.current = null;
  });

  const lastLayout = useRef(layout);
  useLayoutEffect(() => {
    const before = lastLayout.current;
    lastLayout.current = layout;
    if (before === layout || zooming.current) return;
    const t = topmost.current;
    if (!t || box.current!.scrollTop + view.base < 4) return;
    const g = layout.groups.findIndex((v) => v.folder.id === t.folder);
    const i = g < 0 ? -1 : layout.groups[g].photos.indexOf(t.id);
    if (i >= 0) goTo(place(layout, g, i).y + t.off * layout.cell - lead);
  }, [layout]); // eslint-disable-line react-hooks/exhaustive-deps

  // Another order starts at its top.
  const order = useStore((s) => `${s.folderSort} ${s.sortReverse} ${groups.length === 1 ? `${groups[0].folder.sort} ${groups[0].folder.reverse}` : ""}`);
  const lastOrder = useRef(order);
  useLayoutEffect(() => {
    if (lastOrder.current !== order) goTo(0);
    lastOrder.current = order;
  }, [order, goTo]);

  // ----- scrolling -----
  const here = useRef<VisibleFolder | undefined>();
  const tell = useRef(onHere);
  tell.current = onHere;
  const look = useCallback(() => {
    const { layout, lead } = now.current;
    const y = libY() + lead + 1;
    const g = layout.groups[last(layout.tops, y)];
    if (g !== here.current) {
      here.current = g;
      tell.current?.(g);
    }
    if (g && !zooming.current) {
      const h = hit(layout, 0, y);
      topmost.current = { id: layout.groups[h.g].photos[h.i], folder: layout.groups[h.g].folder.id, off: h.fy };
    }
  }, []);
  useEffect(look, [layout, look]);
  useEffect(() => {
    const el = box.current!;
    let rest: number | undefined;
    const moved = () => {
      const at = Math.floor(libY() / STEP) * STEP;
      if (at !== now.current.view.at) setView((v) => ({ ...v, at }));
      look();
      clearTimeout(rest);
      rest = window.setTimeout(() => {
        const { view, layout, size } = now.current;
        const top = el.scrollTop;
        const page = Math.min(layout.total - view.base, STRETCH);
        const move = (view.base > 0 && top < NEAR_END) || (view.base + page < layout.total && page - top - size.h < NEAR_END);
        if (move && !zooming.current) goTo(libY());
      }, 160);
    };
    el.addEventListener("scroll", moved, { passive: true });
    return () => {
      clearTimeout(rest);
      el.removeEventListener("scroll", moved);
    };
  }, [goTo, look]);

  // The viewer closes on a picture: it has to be on screen to shrink back into.
  useEffect(() => {
    if (!active) return;
    const reveal = (id: number) => {
      const { seq, layout, size, lead, foot } = now.current;
      const o = seq.find(id);
      if (o < 0) return;
      const g = last(seq.starts, o);
      const p = place(layout, g, o - seq.starts[g]);
      const y = libY();
      if (p.y >= y + lead && p.y + layout.cell <= y + size.h - foot) return;
      flushSync(() => goTo(p.y - (size.h - layout.cell) / 2));
    };
    const toTop = () => {
      // A long way is a jump and a short glide.
      if (libY() > 3000) flushSync(() => goTo(1200));
      box.current!.scrollTo({ top: 0, behavior: "smooth" });
    };
    grid.current = { reveal, toTop };
    return () => void (grid.current = null);
  }, [active, goTo]);

  useZoom({ box, wrap, win, now, zooming, setView, viewAt });
  usePress(box, now, libY);

  // ----- what is on screen -----
  const { w, h } = size;
  const cells: ReactNode[] = [];
  if (w && groups.length) {
    const over = layout.cols > 5 ? h * 0.7 : h * 1.2;
    const from = view.at - over;
    const to = view.at + STEP + h + over;
    const step = layout.cell + GAP;
    for (let g = last(layout.tops, from); g < groups.length && layout.tops[g] < to; g++) {
      const { folder, photos } = groups[g];
      const head = headOf(heads, g);
      if (head) cells.push(<Head key={`h${folder.id}`} name={folder.name} count={photos.length} y={layout.tops[g] - view.win} />);
      const top = layout.tops[g] + head;
      const a = Math.max(0, Math.floor((from - top) / step)) * layout.cols;
      const b = Math.min(photos.length, Math.max(0, Math.ceil((to - top) / step)) * layout.cols);
      for (let i = a; i < b; i++) {
        cells.push(<Thumb key={photos[i]} id={photos[i]} x={(i % layout.cols) * step} y={top + Math.floor(i / layout.cols) * step - view.win} size={layout.cell} />);
      }
    }
  }
  const label = useCallback(() => here.current?.folder.name ?? "", []);
  return (
    <div className="m-gridwrap" ref={wrap}>
      <div className="m-grid" ref={box}>
        <div className="m-tall" style={{ height: Math.max(0, Math.min(layout.total - view.base, STRETCH)) }}>
          <div className="m-win" ref={win} style={{ top: view.win - view.base }}>
            {cells}
          </div>
        </div>
        {!groups.length && empty}
      </div>
      <Scrubber box={box} base={view.base} total={layout.total} lead={lead} foot={foot} goTo={goTo} label={label} />
    </div>
  );
});

type Now = MutableRefObject<{ layout: Layout; view: View; size: { w: number; h: number }; seq: Seq; lead: number; foot: number; heads: Heads }>;

/**
 * Two fingers: the pictures grow and shrink with them, and the one between the fingers stays
 * there. The rows are always laid out at the next size down and enlarged, so the screen stays
 * full; passing a size swaps the rows under a fading copy of the old ones. Letting go glides to
 * the nearest size.
 */
function useZoom({
  box,
  wrap,
  win,
  now,
  zooming,
  setView,
  viewAt,
}: {
  box: RefObject<HTMLDivElement>;
  wrap: RefObject<HTMLDivElement>;
  win: RefObject<HTMLDivElement>;
  now: Now;
  zooming: MutableRefObject<boolean>;
  setView: (v: View) => void;
  viewAt: (y: number, l: Layout, level: number, fresh?: boolean) => View;
}) {
  useEffect(() => {
    const el = box.current!;
    let frame = 0;
    /** Fingers on the grid; the size a picture is drawn at; the picture between the fingers. */
    let on = false;
    let x = 0;
    let y = 0;
    let vis = 0;
    let focal = { g: 0, i: 0, fx: 0, fy: 0 };
    let at = { s: 1, tx: 0, ty: 0 };
    let gap0 = 1;
    let vis0 = 1;
    /** The last two sizes, for the direction the fingers left in. */
    let trail: { t: number; vis: number }[] = [];
    let ghost: { el: HTMLElement; inner: HTMLElement; x: number; y: number; vis: number } | null = null;

    const cell = (level: number) => cellAt(level, now.current.size.w);
    const gap = (t: TouchList) => Math.max(20, Math.hypot(t[0].clientX - t[1].clientX, t[0].clientY - t[1].clientY));
    const top = () => now.current.view.base + el.scrollTop;

    const draw = () => {
      const { layout: l, size, view } = now.current;
      const p = place(l, focal.g, focal.i);
      const s = vis / l.cell;
      const y0 = top();
      const tx = s >= 1 ? clamp(x - s * (p.x + focal.fx * l.cell), size.w * (1 - s), 0) : (size.w * (1 - s)) / 2;
      const max = s * y0;
      const min = Math.min(max, size.h - s * (l.total - y0));
      const ty = clamp(y - s * (p.y + focal.fy * l.cell - y0), min, max);
      at = { s, tx, ty };
      const st = win.current!.style;
      st.transformOrigin = `0 ${y0 - view.win}px`;
      st.transform = `translate3d(${tx}px, ${ty}px, 0) scale(${s})`;
      if (ghost) {
        const r = vis / ghost.vis;
        ghost.inner.style.transform = `translate3d(${x - r * ghost.x}px, ${y - r * ghost.y}px, 0) scale(${r})`;
      }
    };

    /** A still copy of the screen that fades out over the new rows. */
    const leaveGhost = () => {
      ghost?.el.remove();
      const { view, size, layout: l } = now.current;
      const outer = document.createElement("div");
      outer.className = "m-ghost";
      const inner = document.createElement("div");
      const rows = win.current!.cloneNode(false) as HTMLElement;
      const y0 = top();
      rows.style.top = `${view.win - y0}px`;
      const lo = y0 - view.win + (0 - at.ty) / at.s - l.cell;
      const hi = y0 - view.win + (size.h - at.ty) / at.s;
      for (const c of Array.from(win.current!.children) as HTMLElement[]) {
        const cy = parseFloat(c.style.top);
        if (cy >= lo && cy <= hi) rows.append(c.cloneNode(true));
      }
      inner.append(rows);
      outer.append(inner);
      wrap.current!.append(outer);
      const g = { el: outer, inner, x, y, vis };
      ghost = g;
      outer.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 200, easing: "ease-out", fill: "forwards" }).onfinish = () => {
        outer.remove();
        if (ghost === g) ghost = null;
      };
    };

    const swap = (level: number) => {
      const n = now.current;
      if (n.view.level === level) return;
      leaveGhost();
      const l = layOut(n.layout.groups, level, n.size.w, n.lead, n.foot, n.heads);
      const p = place(l, focal.g, focal.i);
      flushSync(() => setView(viewAt(p.y + focal.fy * l.cell - y, l, level, true)));
    };

    const begin = (t: TouchList) => {
      const n = now.current;
      if (!n.layout.groups.length) return false;
      const r = el.getBoundingClientRect();
      cancelAnimationFrame(frame);
      frame = 0;
      const resumed = zooming.current;
      x = (t[0].clientX + t[1].clientX) / 2 - r.left;
      y = (t[0].clientY + t[1].clientY) / 2 - r.top;
      if (!resumed) {
        zooming.current = true;
        vis = n.layout.cell;
        at = { s: 1, tx: 0, ty: 0 };
        flushSync(() => setView({ ...now.current.view, win: top() }));
        win.current!.style.willChange = "transform";
      }
      focal = hit(now.current.layout, (x - at.tx) / at.s, (y - at.ty) / at.s + top());
      gap0 = gap(t);
      vis0 = vis;
      trail = [];
      return true;
    };

    const finish = () => {
      // What is left of the move becomes scrolling.
      const y0 = top() - at.ty;
      win.current!.style.transform = "";
      win.current!.style.willChange = "";
      zooming.current = false;
      flushSync(() => setView(viewAt(y0, now.current.layout, now.current.view.level)));
      localStorage.setItem(LEVEL_KEY, String(now.current.view.level));
    };

    const settle = () => {
      const level = now.current.view.level;
      const i = LEVELS.indexOf(level);
      const closer = LEVELS[i - 1];
      let to = level;
      if (closer) {
        // How far along to the next size up, and a push from the way the fingers were going.
        const far = Math.log(vis / cell(level)) / Math.log(cell(closer) / cell(level));
        const a = trail[0];
        const b = trail[trail.length - 1];
        const speed = a && b && b.t > a.t ? Math.log(b.vis / a.vis) / (b.t - a.t) : 0;
        if (far + clamp(speed * 260, -0.45, 0.45) > 0.5) to = closer;
      }
      const from = vis;
      const goal = cell(to);
      const start = performance.now();
      const run = (t: number) => {
        const f = clamp((t - start) / (useStore.getState().effects ? SETTLE_MS : 1), 0, 1);
        const e = 1 - Math.pow(1 - f, 4);
        vis = from * Math.pow(goal / from, e);
        if (f < 1) {
          draw();
          frame = requestAnimationFrame(run);
          return;
        }
        vis = goal;
        draw();
        if (to !== now.current.view.level) {
          swap(to);
          draw();
        }
        finish();
      };
      frame = requestAnimationFrame(run);
    };

    const down = (e: TouchEvent) => {
      if (e.touches.length === 2) on = begin(e.touches);
    };
    const move = (e: TouchEvent) => {
      if (!on || e.touches.length !== 2) return;
      if (e.cancelable) e.preventDefault();
      const r = el.getBoundingClientRect();
      x = (e.touches[0].clientX + e.touches[1].clientX) / 2 - r.left;
      y = (e.touches[0].clientY + e.touches[1].clientY) / 2 - r.top;
      const big = cell(LEVELS[0]);
      const small = cell(LEVELS[LEVELS.length - 1]);
      let v = (vis0 * gap(e.touches)) / gap0;
      // Past the ends it gives a little.
      if (v > big) v = big * Math.pow(v / big, 0.35);
      if (v < small) v = small * Math.pow(v / small, 0.25);
      vis = v;
      trail.push({ t: e.timeStamp, vis });
      while (trail.length > 2 && e.timeStamp - trail[0].t > 90) trail.shift();
      if (frame) return;
      // Once per drawn frame, however often the screen reports fingers.
      frame = requestAnimationFrame(() => {
        frame = 0;
        if (!on) return;
        const level = now.current.view.level;
        const i = LEVELS.indexOf(level);
        let to = level;
        if (vis < cell(level) * 0.985) to = LEVELS.find((l) => cell(l) <= vis) ?? LEVELS[LEVELS.length - 1];
        else if (i > 0 && vis > cell(LEVELS[i - 1]) * 1.03) to = LEVELS.find((l) => cell(l) <= vis) ?? level;
        swap(to);
        draw();
      });
    };
    const up = (e: TouchEvent) => {
      if (!on || e.touches.length >= 2) return;
      on = false;
      cancelAnimationFrame(frame);
      frame = 0;
      settle();
    };
    el.addEventListener("touchstart", down, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", up);
    el.addEventListener("touchcancel", up);
    return () => {
      cancelAnimationFrame(frame);
      ghost?.el.remove();
      el.removeEventListener("touchstart", down);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", up);
      el.removeEventListener("touchcancel", up);
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
}

/** Tap opens a picture. Holding starts selecting, and dragging on selects everything on the way. */
function usePress(box: RefObject<HTMLDivElement>, now: Now, libY: () => number) {
  useEffect(() => {
    const el = box.current!;
    let timer: number | undefined;
    let start = { x: 0, y: 0 };
    let held = false;
    let from = -1;
    let kept = new Set<number>();
    const under = (t: Touch) => {
      const { layout, seq } = now.current;
      const r = el.getBoundingClientRect();
      const h = hit(layout, t.clientX - r.left, t.clientY - r.top + libY());
      return seq.starts[h.g] + h.i;
    };
    const down = (e: TouchEvent) => {
      clearTimeout(timer);
      held = false;
      if (e.touches.length > 1 || !(e.target as HTMLElement).closest("[data-cell]")) return;
      const t = e.touches[0];
      start = { x: t.clientX, y: t.clientY };
      timer = window.setTimeout(() => {
        held = true;
        from = under(t);
        kept = new Set(useStore.getState().selected);
        const id = now.current.seq.at(from)!;
        useNav.setState({ selecting: true });
        useStore.setState({ selected: new Set(kept).add(id), anchor: id });
      }, HOLD_MS);
    };
    const move = (e: TouchEvent) => {
      const t = e.touches[0];
      if (!held) {
        if (Math.hypot(t.clientX - start.x, t.clientY - start.y) > 8) clearTimeout(timer);
        return;
      }
      if (e.cancelable) e.preventDefault();
      const to = under(t);
      const next = new Set(kept);
      for (let i = Math.min(from, to); i <= Math.max(from, to); i++) next.add(now.current.seq.at(i)!);
      if (next.size !== useStore.getState().selected.size) useStore.setState({ selected: next });
    };
    const up = () => clearTimeout(timer);
    const click = (e: MouseEvent) => {
      const cell = (e.target as HTMLElement).closest<HTMLElement>("[data-cell]");
      if (held || !cell) return void (held = false);
      const id = Number(cell.dataset.cell);
      if (useNav.getState().selecting) {
        const next = new Set(useStore.getState().selected);
        next.has(id) ? next.delete(id) : next.add(id);
        useStore.setState({ selected: next, anchor: id });
      } else useNav.setState({ viewing: { id, seq: now.current.seq } });
    };
    el.addEventListener("touchstart", down, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", up);
    el.addEventListener("touchcancel", up);
    el.addEventListener("scroll", up, { passive: true });
    el.addEventListener("click", click);
    return () => {
      clearTimeout(timer);
      el.removeEventListener("touchstart", down);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", up);
      el.removeEventListener("touchcancel", up);
      el.removeEventListener("scroll", up);
      el.removeEventListener("click", click);
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
}

const Head = memo(function Head({ name, count, y }: { name: string; count: number; y: number }) {
  return (
    <div className="m-head" style={{ top: y, height: HEAD }}>
      <h2>{name}</h2>
      <span>{count.toLocaleString()}</span>
    </div>
  );
});

const STAR = 1;
const MOVIE = 2;
const SELECTED = 4;

const Thumb = memo(function Thumb({ id, x, y, size }: { id: number; x: number; y: number; size: number }) {
  // One subscription per picture, not one per badge: a flick mounts hundreds of these.
  const flags = useStore((s) => (s.starred.has(id) ? STAR : 0) | (s.videos.has(id) || s.audio.has(id) ? MOVIE : 0) | (s.selected.has(id) ? SELECTED : 0));
  const { src, style, waiting } = useThumbImage(id);
  const [state, setState] = useState<"" | "loading" | "failed">(() => (shown.has(id) ? "" : "loading"));
  const small = size < 60;
  return (
    <div className={`m-cell${flags & SELECTED ? " sel" : ""}`} style={{ left: x, top: y, width: size, height: size }} data-cell={id}>
      {state !== "failed" && (
        <img
          src={src}
          className={state || waiting ? "loading" : ""}
          style={style as CSSProperties}
          decoding="async"
          draggable={false}
          alt=""
          onLoad={() => {
            shown.add(id);
            setState("");
          }}
          onError={() => setState("failed")}
        />
      )}
      {!small && !!(flags & MOVIE) && <PlayGlyph className="m-movie" size={14} />}
      {!small && !!(flags & STAR) && <StarGlyph className="m-star" size={15} filled />}
      <i className="m-tick">{!!(flags & SELECTED) && <TickGlyph size={14} />}</i>
    </div>
  );
});

/** Drag handle on the right edge: any month of a big library in one movement. */
function Scrubber({ box, base, total, lead, foot, goTo, label }: { box: RefObject<HTMLDivElement>; base: number; total: number; lead: number; foot: number; goTo: (y: number) => void; label: () => string }) {
  const [drag, setDrag] = useState<string | null>(null);
  const [on, setOn] = useState(false);
  const knob = useRef<HTMLDivElement>(null);
  const hide = useRef<number>();
  const now = useRef({ base, total, lead, foot, goTo });
  now.current = { base, total, lead, foot, goTo };
  const KNOB = 52;
  const place = useCallback(() => {
    const el = box.current;
    if (!el || !knob.current) return;
    const { base, total, lead, foot } = now.current;
    const room = total - el.clientHeight;
    const track = el.clientHeight - lead - foot - KNOB;
    knob.current.style.transform = `translateY(${lead + clamp(room > 0 ? (base + el.scrollTop) / room : 0, 0, 1) * track}px)`;
  }, [box]);
  useEffect(() => {
    const el = box.current!;
    const move = () => {
      place();
      setOn(true);
      clearTimeout(hide.current);
      hide.current = window.setTimeout(() => setOn(false), 1400);
    };
    el.addEventListener("scroll", move, { passive: true });
    return () => {
      clearTimeout(hide.current);
      el.removeEventListener("scroll", move);
    };
  }, [box, place]);
  useEffect(place);
  const el = box.current;
  if (!el || total < el.clientHeight * 4) return null;
  const go = (e: React.TouchEvent) => {
    const r = el.getBoundingClientRect();
    const f = (e.touches[0].clientY - r.top - lead - KNOB / 2) / (r.height - lead - foot - KNOB);
    goTo(clamp(f, 0, 1) * (total - el.clientHeight));
    setDrag(label());
  };
  const end = () => setDrag(null);
  return (
    <div ref={knob} className={`m-knob${on || drag != null ? " on" : ""}`} onTouchStart={() => setDrag(label())} onTouchMove={go} onTouchEnd={end} onTouchCancel={end}>
      {drag && <span>{drag}</span>}
      <i />
    </div>
  );
}
