import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, ScanProgress } from "../api";
import { useStore } from "../store";
import AlbumPicker from "../components/AlbumPicker";
import ConfirmDialog from "../components/ConfirmDialog";
import TextPrompt from "../components/TextPrompt";
import { PicturesIcon } from "../components/Icons";
import { PhoneAccess, sources } from "./sources";
import Header from "./Header";
import Drawer from "./Drawer";
import MobileGrid from "./MobileGrid";
import MobileTray from "./MobileTray";
import Viewer from "./Viewer";
import DrivePanel from "./DrivePanel";
import "./mobile.css";

/** Coming back to Picaluma looks for new pictures, at most this often. */
const REFRESH_GAP = 10_000;

// Newest month first, as a phone's owner expects; the desktop starts with "recently changed".
if (!localStorage.getItem("picaluma.folderSort")) useStore.setState({ folderSort: "created" });

export default function MobileApp() {
  const [access, setAccess] = useState<PhoneAccess | null>(null);
  const [drawer, setDrawer] = useState(false);
  const [drives, setDrives] = useState(false);
  const viewing = useStore((s) => s.view === "edit" && s.editId != null);
  const empty = useStore((s) => s.snapshot != null && s.snapshot.folders.length === 0);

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

  const openDrives = () => {
    setDrawer(false);
    setDrives(true);
  };

  return (
    <div className="m-app">
      <Header onMenu={() => setDrawer(!drawer)} />
      <div className="m-main">
        <Drawer open={drawer} onClose={() => setDrawer(false)} onDrives={openDrives} />
        <div className="m-body">
          <MobileGrid />
          {empty && access && <Welcome access={access} onAccess={setAccess} onDrives={openDrives} />}
        </div>
      </div>
      <MobileTray />
      {viewing && <Viewer />}
      {drives && <DrivePanel onClose={() => setDrives(false)} />}
      <AlbumPicker />
      <ConfirmDialog />
      <TextPrompt />
    </div>
  );
}

/** Shown while the library is empty: asks for the phone's pictures, or says what to do. */
function Welcome({ access, onAccess, onDrives }: { access: PhoneAccess; onAccess: (a: PhoneAccess) => void; onDrives: () => void }) {
  const scanning = useStore((s) => s.scan.scanning);
  if (scanning) {
    return (
      <div className="m-welcome">
        <div className="spinner" />
        <p>Reading your pictures…</p>
      </div>
    );
  }
  return (
    <div className="m-welcome">
      <PicturesIcon size={56} />
      {access === "ask" && (
        <>
          <p>Picaluma shows the pictures on your phone. They stay here and are never changed.</p>
          <button className="m-button" onClick={() => sources.phoneAsk().then(onAccess)}>
            Show my pictures
          </button>
        </>
      )}
      {access === "no" && <p>Picaluma isn’t allowed to see your pictures. Allow it in Settings › Apps › Picaluma › Photos.</p>}
      {(access === "all" || access === "some") && <p>There are no pictures on this phone yet.</p>}
      <button className="m-link" onClick={onDrives}>
        Browse an online drive
      </button>
    </div>
  );
}
