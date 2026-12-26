import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { confirmAsk } from "../dialogs";
import { BackGlyph, CloudGlyph, FoldersGlyph } from "./icons";
import { DriveFolder, DriveStatus, sources } from "./sources";

/** Online drives: sign in to Dropbox and choose the folders Picaluma shows (its Folder Manager). */
export default function DrivePanel({ onClose }: { onClose: () => void }) {
  const [status, setStatus] = useState<DriveStatus | null>(null);
  const [trail, setTrail] = useState<DriveFolder[]>([{ path: "", name: "Dropbox" }]);
  const [dirs, setDirs] = useState<DriveFolder[] | null>(null);
  const [problem, setProblem] = useState("");
  const here = trail[trail.length - 1];

  const load = useCallback(() => sources.driveStatus().then(setStatus).catch((e) => setProblem(String(e))), []);
  useEffect(() => {
    load();
    const un = listen<string | null>("drive-changed", (e) => {
      setProblem(e.payload ?? "");
      load();
    });
    return () => void un.then((f) => f());
  }, [load]);

  const signedIn = status?.signedIn;
  useEffect(() => {
    if (!signedIn) return;
    let live = true;
    setDirs(null);
    sources
      .driveDirs(here.path)
      .then((d) => live && (setDirs(d), setProblem("")))
      .catch((e) => live && (setDirs([]), setProblem(String(e))));
    return () => {
      live = false;
    };
  }, [signedIn, here.path]);

  const shown = (path: string) => status?.folders.some((f) => f.path === path || f.path === "" || path.startsWith(f.path + "/"));
  const own = (path: string) => status?.folders.some((f) => f.path === path);
  const run = (p: Promise<unknown>) => p.then(load).catch((e) => setProblem(String(e)));

  const tick = (f: DriveFolder) => (
    <button
      className={`m-check${shown(f.path) ? " on" : ""}`}
      disabled={shown(f.path) && !own(f.path)}
      onClick={() => run(own(f.path) ? sources.driveRemove(f.path) : sources.driveAdd(f.path, f.name))}
      aria-label={shown(f.path) ? `Take ${f.name} out of Picaluma` : `Show ${f.name} in Picaluma`}
    >
      ✓
    </button>
  );

  return (
    <div className="m-panel">
      <div className="m-ptop">
        <button className="m-round" onClick={() => (trail.length > 1 ? setTrail(trail.slice(0, -1)) : onClose())} aria-label="Back">
          <BackGlyph size={24} />
        </button>
        <b>{signedIn ? here.name : "Online Drives"}</b>
        <button className="m-link" onClick={onClose}>
          Done
        </button>
      </div>
      {problem && <p className="m-problem">{problem}</p>}
      {status && !signedIn && (
        <div className="m-welcome">
          <CloudGlyph size={64} className="m-hero" />
          <p>See your Dropbox pictures in Picaluma. It can only look: nothing in your Dropbox is changed.</p>
          <button className="m-button" disabled={!status.available} onClick={() => sources.driveSignIn().then(openUrl).catch((e) => setProblem(String(e)))}>
            Sign In to Dropbox
          </button>
          {!status.available && <p className="m-soft">Coming Soon</p>}
          <button className="m-button" disabled>
            Google Drive (Coming Soon)
          </button>
          <button className="m-button" disabled>
            OneDrive (Coming Soon)
          </button>
        </div>
      )}
      {signedIn && (
        <>
          <p className="m-soft">Tick the folders to show. Folders inside them come too.</p>
          <div className="m-dirs">
            {trail.length === 1 && (
              <div className="m-dir">
                <span>
                  <FoldersGlyph size={20} /> All of Dropbox
                </span>
                {tick({ path: "", name: "Dropbox" })}
              </div>
            )}
            {!dirs && <div className="spinner" />}
            {dirs?.map((d) => (
              <div className="m-dir" key={d.path}>
                <button onClick={() => setTrail([...trail, d])}>
                  <FoldersGlyph size={20} /> {d.name}
                </button>
                {tick(d)}
              </div>
            ))}
            {dirs && !dirs.length && trail.length > 1 && <p className="m-soft">No folders in here.</p>}
          </div>
          <div className="m-pfoot">
            <span>{status?.account}</span>
            <button
              className="m-link"
              onClick={async () => {
                if (await confirmAsk("Its pictures leave Picaluma, with their stars and albums. Nothing changes in Dropbox.", { title: "Sign Out of Dropbox", ok: "Sign Out" })) run(sources.driveSignOut());
              }}
            >
              Sign Out
            </button>
          </div>
        </>
      )}
    </div>
  );
}
