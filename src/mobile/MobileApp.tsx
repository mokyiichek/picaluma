import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, ScanProgress } from "../api";
import { useStore } from "../store";
import AlbumPicker from "../components/AlbumPicker";
import ConfirmDialog from "../components/ConfirmDialog";
import TextPrompt from "../components/TextPrompt";
import { grid, stopSelecting, Tab, useNav } from "./nav";
import { PhoneAccess, sources } from "./sources";
import { AlbumsTab, FoldersTab, Insets, PhotosTab, SearchTab, SourcePage } from "./Screens";
import SelectBar from "./SelectBar";
import SortSheet from "./SortSheet";
import Viewer from "./Viewer";
import DrivePanel from "./DrivePanel";
import { AlbumsGlyph, FoldersGlyph, PhotosGlyph, SearchGlyph } from "./icons";
import "./mobile.css";

/** Coming back to Picaluma looks for new pictures, at most this often. */
const REFRESH_GAP = 10_000;

// Newest month first, as a phone's owner expects; the desktop starts with "recently changed".
if (!localStorage.getItem("picaluma.folderSort")) useStore.setState({ folderSort: "created" });

const TABS: [Tab, string, typeof PhotosGlyph][] = [
  ["photos", "Photos", PhotosGlyph],
  ["folders", "Folders", FoldersGlyph],
  ["albums", "Albums", AlbumsGlyph],
  ["search", "Search", SearchGlyph],
];

export default function MobileApp() {
  const [access, setAccess] = useState<PhoneAccess | null>(null);
  const { tab, page, viewing, drives, selecting, sort } = useNav();
  const empty = useStore((s) => s.snapshot != null && s.snapshot.folders.length === 0);
  const [insets, probe] = useInsets();
  /** Tabs stay as they were left; one is made the first time it is opened. */
  const [opened, setOpened] = useState<Set<Tab>>(() => new Set(["photos"]));

  useEffect(() => {
    const s = useStore.getState();
    s.loadSnapshot();
    api.scanStatus().then(s.setScan);
    sources.phoneAccess().then(setAccess);
    // Reloads while pictures stream in: one at a time, and the longer one takes the longer the
    // pause before the next (as on the desktop).
    let timer: number | undefined;
    let took = 0;
    const reload = async () => {
      const started = performance.now();
      await useStore.getState().loadSnapshot().catch(() => {});
      took = performance.now() - started;
      timer = undefined;
    };
    const schedule = () => {
      if (timer === undefined) timer = window.setTimeout(reload, Math.max(200, took * 4));
    };
    const un = [listen("library-changed", schedule), listen<ScanProgress>("scan-progress", (e) => useStore.getState().setScan(e.payload))];
    let last = Date.now();
    const seen = () => {
      if (document.visibilityState !== "visible" || Date.now() - last < REFRESH_GAP) return;
      last = Date.now();
      sources.phoneAccess().then(setAccess); // it may have been changed in Settings
      sources.refresh();
    };
    document.addEventListener("visibilitychange", seen);
    return () => {
      clearTimeout(timer);
      un.forEach((p) => p.then((f) => f()));
      document.removeEventListener("visibilitychange", seen);
    };
  }, []);

  const open = useCallback((to: Tab) => {
    const n = useNav.getState();
    stopSelecting();
    // Tapping the tab you are on goes back, then to the top.
    if (n.page) useNav.setState({ page: null, tab: to });
    else if (n.tab === to) grid.current?.toTop();
    else useNav.setState({ tab: to });
    setOpened((o) => (o.has(to) ? o : new Set(o).add(to)));
  }, []);

  const on = (t: Tab) => tab === t && !page;
  const screen = (t: Tab, El: (p: { insets: Insets; active: boolean }) => JSX.Element) =>
    opened.has(t) && (
      <div className={`m-screen${tab === t ? " on" : ""}`} key={t}>
        <El insets={insets} active={on(t)} />
      </div>
    );

  return (
    <div className={`m-app${selecting ? " m-selecting" : ""}`}>
      <div className="m-probe" ref={probe} />
      {screen("photos", PhotosTab)}
      {screen("folders", FoldersTab)}
      {screen("albums", AlbumsTab)}
      {screen("search", SearchTab)}
      {page && <SourcePage key={JSON.stringify(page)} source={page} insets={insets} />}
      {empty && access && !page && <Welcome access={access} onAccess={setAccess} />}
      {selecting ? (
        <SelectBar />
      ) : (
        <nav className="m-tabs">
          {TABS.map(([id, label, Glyph]) => (
            <button key={id} className={tab === id ? "on" : ""} onClick={() => open(id)} aria-current={tab === id}>
              <Glyph size={26} filled={tab === id} />
              {label}
            </button>
          ))}
        </nav>
      )}
      {viewing && <Viewer key={viewing.seq.length + ":" + viewing.id} start={viewing.id} seq={viewing.seq} />}
      {drives && <DrivePanel onClose={() => useNav.setState({ drives: false })} />}
      {sort && <SortSheet {...sort} onClose={() => useNav.setState({ sort: null })} />}
      <AlbumPicker />
      <ConfirmDialog />
      <TextPrompt />
    </div>
  );
}

/** The space the clock and the home bar take, in pixels. */
function useInsets(): [Insets, React.RefObject<HTMLDivElement>] {
  const ref = useRef<HTMLDivElement>(null);
  const [insets, set] = useState<Insets>({ top: 0, bottom: 0 });
  useLayoutEffect(() => {
    const read = () => {
      const c = getComputedStyle(ref.current!);
      const top = parseFloat(c.paddingTop) || 0;
      const bottom = parseFloat(c.paddingBottom) || 0;
      set((i) => (i.top === top && i.bottom === bottom ? i : { top, bottom }));
    };
    read();
    window.addEventListener("resize", read);
    return () => window.removeEventListener("resize", read);
  }, []);
  return [insets, ref];
}

/** Shown while the library is empty: asks for the phone's pictures, or says what to do. */
function Welcome({ access, onAccess }: { access: PhoneAccess; onAccess: (a: PhoneAccess) => void }) {
  const scanning = useStore((s) => s.scan.scanning);
  return (
    <div className="m-welcome m-cover">
      {scanning ? (
        <>
          <div className="spinner" />
          <p>Reading your pictures…</p>
        </>
      ) : (
        <>
          <PhotosGlyph size={64} className="m-hero" />
          {access === "ask" && (
            <>
              <h1>Your pictures, fast</h1>
              <p>Picaluma shows the pictures on your phone. They stay here and are never changed.</p>
              <button className="m-button" onClick={() => sources.phoneAsk().then(onAccess)}>
                Show My Pictures
              </button>
            </>
          )}
          {access === "no" && <p>Picaluma isn’t allowed to see your pictures. Allow it in Settings › Apps › Picaluma › Photos.</p>}
          {(access === "all" || access === "some") && <p>There are no pictures on this phone yet.</p>}
          <button className="m-link" onClick={() => useNav.setState({ drives: true })}>
            Browse an Online Drive
          </button>
        </>
      )}
    </div>
  );
}
