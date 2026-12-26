import { ReactNode, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { thumbUrl } from "../api";
import { sortFolders, State, useStore, VisibleFolder } from "../store";
import { grid, Source, stopSelecting, useGroups, useNav } from "./nav";
import PhotoGrid from "./PhotoGrid";
import { AlbumsGlyph, BackGlyph, CloseGlyph, CloudGlyph, MovieGlyph, PinGlyph, SearchGlyph, SortGlyph, StarGlyph } from "./icons";

export interface Insets {
  top: number;
  bottom: number;
}
type ScreenProps = { insets: Insets; active: boolean };

const BAR = 54;
const CHIPS = 48;
/** The tabs' height above the home bar (mobile.css). */
const TABS = 54;
const footOf = (i: Insets) => TABS + i.bottom;

/** The see-through bar at the top: a title, and round buttons on the right. */
function Bar({ title, note, back, children, select = true, below }: { title: string; note?: string; back?: () => void; children?: ReactNode; select?: boolean; below?: ReactNode }) {
  const selecting = useNav((n) => n.selecting);
  const count = useStore((s) => (selecting ? s.selected.size : 0));
  return (
    <header className="m-topbar">
      <div className={`m-bar${back ? " m-inner" : ""}`}>
        {back && !selecting && (
          <button className="m-round" onClick={back} aria-label="Back">
            <BackGlyph size={24} />
          </button>
        )}
        <div className="m-titles" onClick={() => grid.current?.toTop()}>
          <h1>{selecting ? (count ? `${count.toLocaleString()} Selected` : "Select Pictures") : title}</h1>
          {!selecting && note && <span>{note}</span>}
        </div>
        {selecting ? (
          <button className="m-pill" onClick={stopSelecting}>
            Done
          </button>
        ) : (
          <>
            {children}
            {select && (
              <button className="m-pill" onClick={() => useNav.setState({ selecting: true })}>
                Select
              </button>
            )}
          </>
        )}
      </div>
      {below}
    </header>
  );
}

const SortButton = ({ folders, here }: { folders: boolean; here: number | null }) => (
  <button className="m-round" onClick={() => useNav.setState({ sort: { folders, here } })} aria-label="Sort">
    <SortGlyph size={22} />
  </button>
);

const reading = (s: State) => (s.scan.scanning && s.scan.photosFound ? `Reading… ${s.scan.photosFound.toLocaleString()}` : "");

/** Every picture, folder after folder. The title is the one on screen. */
export function PhotosTab({ insets, active }: ScreenProps) {
  const [here, setHere] = useState<VisibleFolder>();
  const busy = useStore(reading);
  return (
    <>
      <PhotoGrid source={ALL} lead={insets.top + BAR} foot={footOf(insets)} heads="rest" active={active} onHere={setHere} />
      <Bar title={here?.folder.name ?? "Photos"} note={busy || (here ? here.photos.length.toLocaleString() : "")} select={!!here}>
        {here && <SortButton folders here={here.folder.id} />}
      </Bar>
    </>
  );
}
const ALL: Source = { kind: "all" };
const SEARCH: Source = { kind: "search" };

interface Card {
  key: string;
  name: string;
  count: number;
  cover: number | undefined;
  icon?: ReactNode;
  open: Source;
}
interface Group {
  title: string;
  cards: Card[];
}

/** Covers in rows, with headings; only the rows on screen exist. */
function Cards({ groups, insets, children }: { groups: Group[]; insets: Insets; children?: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(390);
  useLayoutEffect(() => {
    const el = box.current!;
    const measure = () => el.clientWidth && setWidth(el.clientWidth);
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    measure();
    return () => ro.disconnect();
  }, []);
  const cols = Math.max(2, Math.round(width / 195));
  const cover = (width - 32 - 14 * (cols - 1)) / cols;
  const rows = useMemo(() => {
    const out: (string | Card[])[] = [];
    for (const g of groups) {
      if (g.title) out.push(g.title);
      for (let i = 0; i < g.cards.length; i += cols) out.push(g.cards.slice(i, i + cols));
    }
    return out;
  }, [groups, cols]);
  const sizeOf = (i: number) => (typeof rows[i] === "string" ? 52 : cover + 58);
  const v = useVirtualizer({ count: rows.length, getScrollElement: () => box.current, estimateSize: sizeOf, overscan: 4, paddingStart: insets.top + BAR + 6 });
  useEffect(() => v.measure(), [rows, cover]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div className="m-list" ref={box} style={{ paddingBottom: footOf(insets) + 12 }}>
      <div style={{ height: v.getTotalSize(), position: "relative" }}>
        {v.getVirtualItems().map((it) => {
          const r = rows[it.index];
          if (r == null) return null;
          return (
            <div key={it.key} className="m-cards" style={{ transform: `translateY(${it.start}px)`, height: it.size }}>
              {typeof r === "string" ? (
                <h2>{r}</h2>
              ) : (
                r.map((c) => (
                  <button key={c.key} className="m-card" style={{ width: cover }} onClick={() => useNav.setState({ page: c.open })}>
                    <span className="m-coverpic" style={{ height: cover }}>
                      {c.cover != null ? <img src={thumbUrl(c.cover)} alt="" decoding="async" draggable={false} /> : <AlbumsGlyph size={40} />}
                      {c.icon}
                    </span>
                    <b>{c.name}</b>
                    <em>{c.count.toLocaleString()}</em>
                  </button>
                ))
              )}
            </div>
          );
        })}
      </div>
      {children}
    </div>
  );
}

const CloudButton = () => (
  <button className="m-round" onClick={() => useNav.setState({ drives: true })} aria-label="Online Drives">
    <CloudGlyph size={23} />
  </button>
);

const yearOf = (seconds: number) => (seconds ? String(new Date(seconds * 1000).getUTCFullYear()) : "No Date");

export function FoldersTab({ insets }: ScreenProps) {
  const snapshot = useStore((s) => s.snapshot);
  const sort = useStore((s) => s.folderSort);
  const reverse = useStore((s) => s.sortReverse);
  const groups = useMemo(() => {
    const out: Group[] = [];
    for (const f of sortFolders(snapshot?.folders ?? [], "flat", sort, reverse)) {
      if (!f.photos.length) continue;
      const year = sort === "created" ? yearOf(f.dateMin) : "";
      if (!out.length || out[out.length - 1].title !== year) out.push({ title: year, cards: [] });
      // "December 2026" under "2026" is just December.
      const name = year && f.name.endsWith(` ${year}`) ? f.name.slice(0, -year.length - 1) : f.name;
      out[out.length - 1].cards.push({ key: `f${f.id}`, name, count: f.photos.length, cover: f.photos[0], open: { kind: "folder", id: f.id } });
    }
    return out;
  }, [snapshot, sort, reverse]);
  return (
    <>
      <Cards groups={groups} insets={insets} />
      <Bar title="Folders" note={snapshot ? snapshot.folders.length.toLocaleString() : ""} select={false}>
        <CloudButton />
        <SortButton folders here={null} />
      </Bar>
    </>
  );
}

export function AlbumsTab({ insets }: ScreenProps) {
  const snapshot = useStore((s) => s.snapshot);
  const starred = useStore((s) => s.starred);
  const videos = useStore((s) => s.videos);
  const places = useStore((s) => s.geotagged);
  const sort = useStore((s) => s.folderSort);
  const reverse = useStore((s) => s.sortReverse);
  const groups = useMemo(() => {
    const folders = sortFolders(snapshot?.folders ?? [], "flat", sort, reverse);
    const firstIn = (set: Set<number>) => {
      if (set.size) for (const f of folders) for (const p of f.photos) if (set.has(p)) return p;
      return undefined;
    };
    const kind = (key: "starred" | "movies" | "places", name: string, set: Set<number>, icon: ReactNode): Card => ({ key, name, count: set.size, cover: firstIn(set), icon, open: { kind: key } });
    const out: Group[] = [
      {
        title: "",
        cards: [
          kind("starred", "Starred", starred, <StarGlyph size={20} filled className="m-corner" />),
          kind("movies", "Movies", videos, <MovieGlyph size={20} filled className="m-corner" />),
          kind("places", "Places", places, <PinGlyph size={20} className="m-corner" />),
        ],
      },
    ];
    const albums = snapshot?.albums ?? [];
    if (albums.length) out.push({ title: "My Albums", cards: albums.map((a) => ({ key: `a${a.id}`, name: a.name, count: a.photos.length, cover: a.photos[0], open: { kind: "album", id: a.id } })) });
    return out;
  }, [snapshot, starred, videos, places, sort, reverse]);
  return (
    <>
      <Cards groups={groups} insets={insets}>
        {!snapshot?.albums.length && <p className="m-hint">To make an album, tap Select in Photos, pick some pictures, then Add to Album.</p>}
      </Cards>
      <Bar title="Albums" select={false}>
        <CloudButton />
      </Bar>
    </>
  );
}

export function SearchTab({ insets, active }: ScreenProps) {
  const query = useStore((s) => s.query);
  const search = useStore((s) => s.search);
  const only = useNav((n) => n.only);
  const input = useRef<HTMLInputElement>(null);
  const groups = useGroups(SEARCH);
  const any = !!search || only.starred || only.movies || only.places;
  const count = useMemo(() => groups.reduce((n, g) => n + g.photos.length, 0), [groups]);
  useEffect(() => {
    if (active && !useStore.getState().query) input.current?.focus({ preventScroll: true });
  }, [active]);
  const chip = (key: keyof typeof only, label: string, icon: ReactNode) => (
    <button className={only[key] ? "on" : ""} aria-pressed={only[key]} onClick={() => useNav.setState({ only: { ...only, [key]: !only[key] } })}>
      {icon}
      {label}
    </button>
  );
  const nothing = any ? (
    <div className="m-none">No pictures match.</div>
  ) : (
    <div className="m-none">
      <SearchGlyph size={44} />
      <p>Search by folder, name, caption, tag or camera.</p>
    </div>
  );
  return (
    <>
      <PhotoGrid source={SEARCH} lead={insets.top + BAR + CHIPS} foot={footOf(insets)} heads="all" active={active} empty={nothing} />
      <header className="m-topbar">
        <div className="m-bar">
          <label className="m-search">
            <SearchGlyph size={19} />
            <input
              ref={input}
              value={query}
              placeholder="Search"
              enterKeyHint="search"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              onChange={(e) => useStore.getState().runSearch(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && input.current?.blur()}
            />
            {query && (
              <button onClick={() => useStore.getState().clearSearch()} aria-label="Clear the Search">
                <CloseGlyph size={18} />
              </button>
            )}
          </label>
        </div>
        <div className="m-chips">
          {chip("starred", "Starred", <StarGlyph size={16} filled={only.starred} />)}
          {chip("movies", "Movies", <MovieGlyph size={17} filled={only.movies} />)}
          {chip("places", "Places", <PinGlyph size={16} />)}
          {any && <span>{count.toLocaleString()}</span>}
        </div>
      </header>
    </>
  );
}

const NAMES = { starred: "Starred", movies: "Movies", places: "Places", all: "Photos", search: "Search" };

/** One folder or album, sliding in over the tabs. Dragging from the left edge goes back. */
export function SourcePage({ source, insets }: { source: Source; insets: Insets }) {
  const el = useRef<HTMLDivElement>(null);
  const groups = useGroups(source);
  const folder = groups[0]?.folder;
  const one = source.kind === "folder" || source.kind === "album";
  const title = useStore((s) => (source.kind === "folder" ? s.folderById.get(source.id)?.name : source.kind === "album" ? s.snapshot?.albums.find((a) => a.id === source.id)?.name : NAMES[source.kind])) ?? "";
  const count = useMemo(() => groups.reduce((n, g) => n + g.photos.length, 0), [groups]);

  const slide = (from: string, to: string, done?: () => void) => {
    const a = el.current!.animate([{ transform: from }, { transform: to }], { duration: useStore.getState().effects ? 230 : 0, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)", fill: done ? "forwards" : "none" });
    if (done) a.onfinish = done;
  };
  useLayoutEffect(() => slide("translateX(100%)", "none"), []);
  const leave = useCallback((from = "none") => {
    stopSelecting();
    slide(from, "translateX(100%)", () => useNav.getState().page === source && useNav.setState({ page: null }));
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const p = el.current!;
    let from = -1;
    let x = 0;
    let when = 0;
    const down = (e: TouchEvent) => {
      from = e.touches.length === 1 && e.touches[0].clientX < 26 ? e.touches[0].clientX : -1;
      x = 0;
      when = e.timeStamp;
    };
    const move = (e: TouchEvent) => {
      if (from < 0) return;
      x = Math.max(0, e.touches[0].clientX - from);
      if (x > 6 && e.cancelable) e.preventDefault();
      p.style.transform = `translate3d(${x}px, 0, 0)`;
    };
    const up = (e: TouchEvent) => {
      if (from < 0) return;
      from = -1;
      const at = `translateX(${x}px)`;
      p.style.transform = "";
      if (x > p.clientWidth * 0.35 || (x > 40 && x / (e.timeStamp - when) > 0.4)) leave(at);
      else if (x) slide(at, "none");
    };
    p.addEventListener("touchstart", down, { passive: true });
    p.addEventListener("touchmove", move, { passive: false });
    p.addEventListener("touchend", up);
    p.addEventListener("touchcancel", up);
    return () => {
      p.removeEventListener("touchstart", down);
      p.removeEventListener("touchmove", move);
      p.removeEventListener("touchend", up);
      p.removeEventListener("touchcancel", up);
    };
  }, [leave]);

  return (
    <div className="m-screen m-page on" ref={el}>
      <PhotoGrid source={source} lead={insets.top + BAR} foot={footOf(insets)} heads={one ? "none" : "all"} active empty={<div className="m-none">There are no pictures here.</div>} />
      <Bar title={title} note={count.toLocaleString()} back={() => leave()} select={count > 0}>
        {folder && <SortButton folders={!one} here={one ? folder.id : null} />}
      </Bar>
    </div>
  );
}
