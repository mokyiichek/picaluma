import { useEffect, useRef, useState } from "react";
import { api, Face, faceUrl, FaceGroup, Person } from "../api";
import { useStore } from "../store";
import { confirmAsk, notify } from "../dialogs";
import { offerFaceModels } from "../faceModels";

const NO_PEOPLE: Person[] = [];
const PAGE = 30;

/** Reload the library (People list, counts) after a change. */
export const refreshPeople = () => useStore.getState().loadSnapshot();

/** Names typed so far, for autocomplete in every "Add a name" box. */
export function PeopleNames() {
  const people = useStore((s) => s.snapshot?.people ?? NO_PEOPLE);
  return (
    <datalist id="people-names">
      {people.map((p) => (
        <option key={p.id} value={p.name} />
      ))}
    </datalist>
  );
}

/** A face close-up. Double-click opens its picture. */
export function FaceTile({ face, size = 64, dim, onClick, children }: { face: Face; size?: number; dim?: boolean; onClick?: () => void; children?: React.ReactNode }) {
  return (
    <div
      className={`face-tile${dim ? " dim" : ""}`}
      style={{ width: size, height: size }}
      title={face.name ?? "Double-click to open the picture"}
      onClick={onClick}
      onDoubleClick={() => useStore.getState().openEditor(face.photoId)}
    >
      <img src={faceUrl(face.id)} alt="" draggable={false} loading="lazy" />
      {children}
    </div>
  );
}

/** A big face with ✓ and ✗ under it, to say whether it is the person. */
function FaceCard({ face, yes, no, onYes, onNo }: { face: Face; yes: string; no: string; onYes: () => void; onNo: () => void }) {
  return (
    <div className="face-card">
      <FaceTile face={face} size={96} />
      <div className="face-card-acts">
        <button className="yes" title={yes} onClick={onYes}>
          ✓
        </button>
        <button className="no" title={no} onClick={onNo}>
          ✗
        </button>
      </div>
    </div>
  );
}

/**
 * Tools › People Manager, Picasa's way: each unknown person (faces that look alike) with a name
 * box and ✓ / ✗ under every face, and faces suggested for named people to confirm the same way.
 */
export default function PeopleManager() {
  const pm = useStore((s) => s.peopleManager);
  const people = useStore((s) => s.snapshot?.people ?? NO_PEOPLE);
  const unnamed = useStore((s) => s.snapshot?.unnamed ?? 0);
  const snapshot = useStore((s) => s.snapshot);
  const progress = useStore((s) => s.faceProgress);
  const models = useStore((s) => s.faceModels);
  const [groups, setGroups] = useState<FaceGroup[]>([]);
  const [limit, setLimit] = useState(PAGE);
  const [loading, setLoading] = useState(true);
  const [regrouping, setRegrouping] = useState(false);
  const one = pm?.tab === "unnamed" ? pm.group : undefined;

  useEffect(() => {
    if (pm?.tab !== "unnamed") return;
    let live = true;
    const load: Promise<FaceGroup[]> =
      one != null ? api.groupFaces(one, 2000).then((faces) => (faces.length ? [{ group: one, count: faces.length, faces }] : [])) : api.unnamedGroups(0, limit);
    load.then((g) => {
      if (!live) return;
      setGroups(g);
      setLoading(false);
    });
    return () => {
      live = false;
    };
  }, [pm?.tab, one, limit, snapshot]);

  useEffect(() => {
    if (!pm) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && useStore.getState().view === "library" && !(e.target as HTMLElement).closest("input")) useStore.getState().setPeopleManager(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [pm != null]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!pm) return null;
  const suggesting = people.filter((p) => p.suggestions > 0 && (pm.person == null || p.id === pm.person));
  const totalSuggestions = people.reduce((n, p) => n + p.suggestions, 0);
  const setTab = (tab: "unnamed" | "suggestions") => useStore.getState().setPeopleManager({ tab });
  const regroup = async () => {
    setRegrouping(true);
    try {
      await api.regroupFaces();
      useStore.getState().setPeopleManager({ tab: "unnamed" });
      await refreshPeople();
    } catch (e) {
      notify(String(e), "error");
    } finally {
      setRegrouping(false);
    }
  };

  return (
    <div className="people-manager">
      <div className="pm-head">
        <h2>People Manager</h2>
        <div className="pm-tabs">
          <button className={`opt-tab${pm.tab === "unnamed" ? " active" : ""}`} onClick={() => setTab("unnamed")}>
            Unknown people ({unnamed.toLocaleString()} faces)
          </button>
          <button className={`opt-tab${pm.tab === "suggestions" ? " active" : ""}`} onClick={() => setTab("suggestions")}>
            Suggestions ({totalSuggestions.toLocaleString()})
          </button>
        </div>
        <span className="pm-status">
          {regrouping ? "Grouping faces…" : progress.running ? `Finding faces… ${progress.done.toLocaleString()} of ${progress.total.toLocaleString()} pictures` : ""}
        </span>
        <button className="tbtn" disabled={regrouping || !unnamed} title={"Regroup faces\nSort the unnamed faces into people again, by likeness"} onClick={regroup}>
          Regroup
        </button>
        <button className="tbtn" onClick={() => useStore.getState().setPeopleManager(null)}>
          Back to Library
        </button>
      </div>
      <div className="pm-hint">Click ✓ to confirm a face is this person, ✗ if it isn't. Double-click a face to see its picture.</div>
      <div className="pm-body">
        {pm.tab === "unnamed" ? (
          <>
            {one != null && (
              <button className="link pm-back" onClick={() => setTab("unnamed")}>
                ‹ All unknown people
              </button>
            )}
            {!loading && !groups.length && (
              <p className="pm-empty">
                {models && !models.ready ? (
                  models.downloading ? (
                    "Downloading the face models…"
                  ) : (
                    <button className="tbtn" onClick={() => offerFaceModels()}>
                      Download the face models to find faces…
                    </button>
                  )
                ) : progress.running ? (
                  "Faces will appear here as Picaluma finds them."
                ) : one != null ? (
                  "Everyone here has a name now."
                ) : (
                  "No unnamed faces. Everyone has a name!"
                )}
              </p>
            )}
            {groups.map((g) => (
              <UnknownPerson key={g.group} group={g} full={one != null} />
            ))}
            {one == null && groups.length >= limit && (
              <button className="tbtn pm-more" onClick={() => setLimit(limit + PAGE)}>
                Show more people
              </button>
            )}
          </>
        ) : (
          <>
            {!suggesting.length && <p className="pm-empty">No suggestions to review. Name more faces and Picaluma will suggest who else looks like them.</p>}
            {suggesting.map((p) => (
              <SuggestionBlock key={p.id} person={p} />
            ))}
          </>
        )}
      </div>
      <PeopleNames />
    </div>
  );
}

/** An unknown person: faces that look alike, a name box, and ✓ / ✗ under each face. */
function UnknownPerson({ group, full }: { group: FaceGroup; full: boolean }) {
  const [faces, setFaces] = useState(group.faces);
  const [count, setCount] = useState(group.count);
  const [all, setAll] = useState(full);
  const [name, setName] = useState("");
  const [nudge, setNudge] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    setFaces(group.faces);
    setCount(group.count);
  }, [group]);
  const shown = all ? faces : faces.slice(0, 24);
  const drop = (ids: number[]) => {
    setFaces((f) => f.filter((x) => !ids.includes(x.id)));
    setCount((c) => c - ids.length);
  };
  const askName = () => {
    input.current?.focus();
    setNudge(true);
    setTimeout(() => setNudge(false), 900);
  };
  const run = async (fn: () => Promise<unknown>) => {
    try {
      await fn();
      await refreshPeople();
    } catch (e) {
      notify(String(e), "error");
    }
  };
  const yes = (f: Face) => {
    const n = name.trim();
    if (!n) return askName();
    drop([f.id]);
    run(() => api.nameFaces([f.id], [], n));
  };
  const no = (f: Face) => {
    drop([f.id]);
    run(() => api.ungroupFaces([f.id]));
  };
  const confirmAll = () => {
    const n = name.trim();
    if (!n) return askName();
    // Faces taken out (✗) have left the group, so naming the group names just the rest.
    run(() => api.nameFaces([], [group.group], n));
  };
  const ignore = async () => {
    if (!(await confirmAsk(`Hide these ${count.toLocaleString()} faces from People?`, { ok: "Ignore" }))) return;
    run(async () => api.ignoreFaces(count > faces.length ? (await api.groupFaces(group.group, 100000)).map((f) => f.id) : faces.map((f) => f.id)));
  };
  if (!faces.length) return null;
  return (
    <div className="pm-group">
      <div className="pm-suggest-head">
        <img className="face-ico big" src={faceUrl(faces[0].id)} alt="" />
        <b>Unknown person</b>
        <span className="muted">
          {count.toLocaleString()} face{count === 1 ? "" : "s"}
        </span>
        <input
          ref={input}
          className={nudge ? "nudge" : ""}
          list="people-names"
          placeholder="Add a name"
          value={name}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && confirmAll()}
        />
        <button className="tbtn" disabled={!name.trim()} title={"Confirm all\nName every face here (except the ones you took out with ✗)"} onClick={confirmAll}>
          ✓ Confirm all
        </button>
        <button className="tbtn" title={"Ignore\nHide these faces from People"} onClick={ignore}>
          Ignore
        </button>
      </div>
      <div className="pm-faces">
        {shown.map((f) => (
          <FaceCard
            key={f.id}
            face={f}
            yes={name.trim() ? `This is ${name.trim()}` : "Type a name first, then ✓ the faces that are them"}
            no="Not the same person: take this face out"
            onYes={() => yes(f)}
            onNo={() => no(f)}
          />
        ))}
        {!all && faces.length > shown.length && (
          <button className="face-more big" onClick={() => setAll(true)}>
            +{(faces.length - shown.length).toLocaleString()}
          </button>
        )}
      </div>
      {all && count > faces.length && <div className="muted pm-rest">and {(count - faces.length).toLocaleString()} more like these</div>}
    </div>
  );
}

/** "Is this <name>?": faces that look like a named person, to confirm ✓ or reject ✗. */
function SuggestionBlock({ person }: { person: Person }) {
  const snapshot = useStore((s) => s.snapshot);
  const [faces, setFaces] = useState<Face[]>([]);
  useEffect(() => {
    api.personFaces(person.id, true).then(setFaces);
  }, [person.id, snapshot]);
  const act = async (fn: () => Promise<void>, ids: number[]) => {
    setFaces((f) => f.filter((x) => !ids.includes(x.id)));
    await fn();
    await refreshPeople();
  };
  if (!faces.length) return null;
  const ids = faces.map((f) => f.id);
  return (
    <div className="pm-group">
      <div className="pm-suggest-head">
        {person.cover != null && <img className="face-ico big" src={faceUrl(person.cover)} alt="" />}
        <b>Is this {person.name}?</b>
        <span className="muted">{faces.length.toLocaleString()} suggestions</span>
        <button className="tbtn" onClick={() => act(() => api.confirmFaces(ids), ids)}>
          ✓ Confirm all
        </button>
        <button
          className="tbtn"
          onClick={async () => {
            if (await confirmAsk(`None of these ${faces.length} faces are ${person.name}?`, { ok: "Reject all" })) act(() => api.rejectFaces(ids), ids);
          }}
        >
          ✗ Reject all
        </button>
      </div>
      <div className="pm-faces">
        {faces.map((f) => (
          <FaceCard
            key={f.id}
            face={f}
            yes={`Yes, this is ${person.name}`}
            no={`No, this isn't ${person.name}`}
            onYes={() => act(() => api.confirmFaces([f.id]), [f.id])}
            onNo={() => act(() => api.rejectFaces([f.id]), [f.id])}
          />
        ))}
      </div>
    </div>
  );
}
