import { thumbUrl } from "../api";
import { Edit } from "../effects";
import { emailPhotos, exportPhotos, printPhotos } from "../actions";
import { recordEdits } from "../undo";
import { plural } from "../format";
import { isPersonId, isPicture, isProjectId, selectVisible, useStore } from "../store";
import { ClearSelIcon, EmailIcon, ExportIcon, HoldIcon, InfoIcon, PersonIcon, PicturesIcon, PinIcon, PrintIcon, RotateIcon, StarIcon, TagIcon, ZoomIcon } from "./Icons";

/**
 * The Edit view zoom slider: left fits the picture to the window, the mark in the middle is actual
 * size (100%; twice the fitted size for a picture that already shows at actual size), and the
 * right end twice that (at least 8 × fitted). Each half is a log scale. Near the middle it snaps.
 */
const SNAP = 35;
function zoomScale(actual: number) {
  const mid = actual > 1.05 ? actual : 2;
  const max = Math.max(8, mid * 2);
  return {
    toPos: (z: number) => (z <= mid ? (Math.log(z) / Math.log(mid)) * 500 : 500 + (Math.log(z / mid) / Math.log(max / mid)) * 500),
    toZoom: (v: number) => (v <= 500 ? Math.pow(mid, v / 500) : mid * Math.pow(max / mid, (v - 500) / 500)),
    mid,
  };
}

export default function Tray() {
  const selected = useStore((s) => s.selected);
  const visible = useStore(selectVisible);
  const current = useStore((s) => s.currentFolderId);
  const view = useStore((s) => s.view);
  const thumbSize = useStore((s) => s.thumbSize);
  const setThumbSize = useStore((s) => s.setThumbSize);
  const editZoom = useStore((s) => s.editZoom);
  const editActual = useStore((s) => s.editActual);
  const zs = zoomScale(editActual);
  const toggleProps = useStore((s) => s.toggleProps);
  const showProps = useStore((s) => s.showProps);
  const sidePanel = useStore((s) => s.sidePanel);
  const toggleTags = useStore((s) => s.toggleTags);
  const togglePeople = useStore((s) => s.togglePeople);
  const togglePlaces = useStore((s) => s.togglePlaces);
  const clearSelection = useStore((s) => s.clearSelection);
  const toggleStar = useStore((s) => s.toggleStar);
  const held = useStore((s) => s.held);
  const allStarred = useStore((s) => s.selected.size > 0 && [...s.selected].every((id) => s.starred.has(id)));

  const folderPhotos = visible.find((v) => v.folder.id === current)?.photos ?? [];
  // The tray holds the held pictures plus the current selection (Picasa's Hold).
  const heldSet = new Set(held);
  const ids = [...held, ...[...selected].filter((id) => !heldSet.has(id))];
  // Email / Print / Export act on the selection, or the whole folder when nothing is selected (as in Picasa).
  const targets = ids.length ? ids : folderPhotos;
  const stack = targets.slice(0, 3);
  const kind = current == null || current > 0 ? "Folder" : isProjectId(current) ? "Project" : isPersonId(current) ? "Person" : "Album";
  const label = held.length
    ? `${plural(held.length, "photo")} held${ids.length > held.length ? ` + ${ids.length - held.length} selected` : ""}`
    : ids.length
      ? `${plural(ids.length, "photo")} selected`
      : folderPhotos.length
        ? `${kind} Selected - ${plural(folderPhotos.length, "photo")}`
        : "";
  // Movies and documents (PDF, Office) don't rotate: Rotate is greyed out when only those are in the tray.
  const canRotate = useStore((s) => ids.some((id) => isPicture(s, id)));
  const canHold = [...selected].some((id) => !heldSet.has(id));

  // Undoable like the menu's Rotate (Edit › Undo Rotate).
  const rotate = (deg: number) => {
    const s = useStore.getState();
    const pics = ids.filter((id) => isPicture(s, id));
    recordEdits("Rotate", pics, () => {
      for (const id of pics) {
        const list: Edit[] = [...(s.edits.get(id) ?? []), { op: "rotate", v: deg }];
        s.setPhotoEdits(id, list);
      }
    });
  };

  return (
    <div className="tray">
      <div className="holding">
        <div className="stack">
          {stack.map((id, i) => (
            <img key={id} src={thumbUrl(id)} style={{ left: 4 + i * 6, top: 4 + i * 2, transform: `rotate(${(i - 1) * 6}deg)` }} alt="" />
          ))}
        </div>
        {label ? <span className="tag">{label}</span> : <span className="label">Selection</span>}
        <span className="label" />
      </div>
      <div className="side-btns">
        <button className={`tbtn icon${held.length ? " pressed" : ""}`} title="Hold: keep the selected pictures in the tray while you look in other folders" onClick={() => useStore.getState().holdSelection()} disabled={!canHold}>
          <HoldIcon />
        </button>
        <button
          className="tbtn icon"
          title="Clear the tray"
          onClick={() => {
            clearSelection();
            useStore.getState().clearHeld();
          }}
          disabled={!ids.length}
        >
          <ClearSelIcon />
        </button>
        <button className="tbtn icon" title="Add selected pictures to an album" disabled={!ids.length} onClick={() => useStore.getState().setAlbumPicker(ids)}>
          <PicturesIcon />
        </button>
      </div>
      <div className="mid">
        <div className="row">
          <button className={`tbtn icon${allStarred ? " pressed" : ""}`} title="Star / unstar" disabled={!ids.length} onClick={() => toggleStar(ids)}>
            <StarIcon filled={allStarred} />
          </button>
          <button className="tbtn icon" title="Rotate counterclockwise" disabled={!canRotate} onClick={() => rotate(-90)}>
            <RotateIcon dir="left" />
          </button>
          <button className="tbtn icon" title="Rotate clockwise" disabled={!canRotate} onClick={() => rotate(90)}>
            <RotateIcon dir="right" />
          </button>
        </div>
        <div className="row">
          <button className="tray-action" disabled={!targets.length} title={`E-mail ${plural(targets.length, "picture")}`} onClick={() => emailPhotos(targets)}>
            <EmailIcon />
            Email
          </button>
          <button className="tray-action" disabled={!targets.length} title={`Print ${plural(targets.length, "picture")}`} onClick={() => printPhotos(targets)}>
            <PrintIcon />
            Print
          </button>
          <button className="tray-action" disabled={!targets.length} title={`Export ${plural(targets.length, "picture")} with edits applied`} onClick={() => exportPhotos(targets)}>
            <ExportIcon />
            Export
          </button>
        </div>
      </div>
      <div className="right">
        {view === "library" && (
          <span style={{ display: "flex", alignItems: "center", gap: 6 }} title="Thumbnail size">
            <PicturesIcon size={16} />
            <input className="slider" type="range" min={70} max={330} value={thumbSize} onChange={(e) => setThumbSize(Number(e.target.value))} />
          </span>
        )}
        {view === "edit" && (
          // Edit view: the zoom slider, as in Picasa (left fits the picture to the window).
          <span
            style={{ display: "flex", alignItems: "center", gap: 6 }}
            title={`Zoom: ${Math.round((editZoom / editActual) * 100)}% of actual size. Left fits the window; the middle mark is ${editActual > 1.05 ? "actual size" : "2×"}.`}
          >
            <ZoomIcon size={16} />
            <span className="zoom-slider">
              <input
                className="slider"
                type="range"
                min={0}
                max={1000}
                value={Math.round(zs.toPos(editZoom))}
                onChange={(e) => {
                  const v = Number(e.target.value);
                  useStore.getState().setEditZoom(Math.abs(v - 500) < SNAP ? zs.mid : zs.toZoom(v));
                }}
                onDoubleClick={() => useStore.getState().setEditZoom(1)}
              />
              <i className="zoom-mid" />
            </span>
          </span>
        )}
        <span className="tray-panels">
          <button className={`tbtn icon${showProps && sidePanel === "people" ? " pressed" : ""}`} title="People in this picture" onClick={togglePeople}>
            <PersonIcon size={16} />
          </button>
          <button className={`tbtn icon${showProps && sidePanel === "places" ? " pressed" : ""}`} title="Places: where the pictures were taken" onClick={togglePlaces}>
            <PinIcon size={16} />
          </button>
          <button className={`tbtn icon${showProps && sidePanel === "tags" ? " pressed" : ""}`} title="Tags (Ctrl+T)" onClick={toggleTags}>
            <TagIcon size={16} />
          </button>
          <button className={`tbtn icon${showProps && sidePanel === "props" ? " pressed" : ""}`} title="Properties (Alt+Enter)" onClick={toggleProps}>
            <InfoIcon size={16} />
          </button>
        </span>
      </div>
    </div>
  );
}
