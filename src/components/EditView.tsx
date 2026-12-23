import { isMac, mod } from "../platform";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, photoUrl, thumbUrl, Photo, photoVersion } from "../api";
import { CropRect, cropViewBox, displayAspect, Edit, EFFECTS, Param, render, renderToCanvas, SLIDER_OPS, sliderValue, straightenScale, TABS, turnRect } from "../effects";
import { flightThumb, useEditedThumb, useThumbImage } from "../editedThumbs";
import { zoomInArrival } from "../deleteAnim";
import { editorGo, slideInArrival, turnBetween, turnIn } from "../navAnim";
import { hasPixelOps, LEVEL_OPS, measureLevels } from "../pixelfx";
import { newPixelTool, PIXEL_TOOLS, PixelTool, PixelToolOverlay, PixelToolPanel, toolEdit, worksOnOriginal } from "./PixelTools";
import { CropOverlay, CropPanel, StraightenBar, Tool } from "./Tools";
import { selectEditorSequence, useStore } from "../store";
import { editHistory, editorPending, editorUndoDelete } from "../undo";
import { ArrowIcon, BackIcon, BrushIcon, FixIcon, PlayIcon, SaveIcon, SunIcon, WrenchIcon } from "./Icons";
import { usePhoto } from "./PropertiesPanel";
import PdfEditor from "./PdfView";
import OfficeEditor from "./OfficeView";
import { usePhotoFaces } from "./PeoplePanel";
import { askText, notify } from "../dialogs";
import { menuOwnsShortcut } from "../nativeMenu";
import { EFFECT_TIPS } from "../tips";
import { savePictures, undoSave } from "../actions";

const STAGE_PAD = 14;
/** Edit view zoom steps, as multiples of the fitted size. */
const ZOOMS = [1, 1.25, 1.5, 2, 3, 4, 6, 8];
type Zoom = { z: number; x: number; y: number };
const FIT: Zoom = { z: 1, x: 0, y: 0 };

type ToolName = "crop" | "straighten" | PixelTool["kind"];
let lastTab = "fixes";
/** Effects that open a tool instead of applying straight away. */
const TOOL_EFFECTS: Record<string, ToolName> = { crop: "crop", straighten: "straighten", redeye: "redeye", retouch: "retouch", text: "text", focalZoom: "focal" };

/** Canvas rendering of the edit stack for effects CSS can't show (Red-eye, Retouch, Text…). */
function usePixelPreview(id: number, edits: Edit[], enabled: boolean, maxSource = 2000): string | null {
  const [preview, setUrl] = useState<{ id: number; url: string } | null>(null);
  const key = enabled ? `${maxSource}:${JSON.stringify(edits)}` : "";
  useEffect(() => {
    if (!enabled) {
      setUrl((old) => {
        if (old) URL.revokeObjectURL(old.url);
        return null;
      });
      return;
    }
    let cancelled = false;
    const timer = setTimeout(async () => {
      try {
        const canvas = await renderToCanvas(photoUrl(id), edits, maxSource, false);
        const blob = await new Promise<Blob | null>((ok) => canvas.toBlob(ok, "image/jpeg", 0.92));
        canvas.width = 0; // free the render canvas; the preview is the JPEG from here on
        if (cancelled || !blob) return;
        const next = URL.createObjectURL(blob);
        setUrl((old) => {
          if (old) URL.revokeObjectURL(old.url);
          return { id, url: next };
        });
      } catch {
        /* keep showing the CSS rendering */
      }
    }, 150); // let quick successive changes (sliders, clicks) settle before rendering
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [id, key]); // eslint-disable-line react-hooks/exhaustive-deps
  // The next picture never shows the previous one's preview while its own is being made.
  return preview?.id === id ? preview.url : null;
}

/** Oriented thumbnail aspect ratios, filled by the grid as thumbnails load. */
export { aspectCache } from "../aspect";
import { aspectCache } from "../aspect";

/** Shared editor state: the current photo's edit stack plus a redo stack. */
function useEditStack(id: number | null) {
  const edits = useStore((s) => (id != null ? s.edits.get(id) : undefined)) ?? EMPTY;
  const setPhotoEdits = useStore((s) => s.setPhotoEdits);
  const [redo, setRedo] = useState<Edit[]>([]);
  useEffect(() => setRedo([]), [id]);
  // A saved picture with nothing left to undo: Undo becomes Undo Save (the original comes back
  // with its edits, which can then be undone one by one).
  const [saved, setSaved] = useState(false);
  const version = id != null ? thumbUrl(id) : "";
  useEffect(() => {
    if (id == null || edits.length) return setSaved(false);
    let live = true;
    api.savedOriginals([id]).then(
      (r) => live && setSaved(r.includes(id)),
      () => live && setSaved(false),
    );
    return () => {
      live = false;
    };
  }, [id, version, edits.length === 0]); // eslint-disable-line react-hooks/exhaustive-deps

  const apply = useCallback(
    (op: string, v?: number, r?: CropRect) => {
      if (id == null) return;
      const last = edits[edits.length - 1];
      const e: Edit = r ? { op, r } : { op, v };
      const next = SLIDER_OPS.has(op) && last?.op === op ? [...edits.slice(0, -1), e] : [...edits, e];
      setPhotoEdits(id, next);
      setRedo([]);
    },
    [id, edits, setPhotoEdits],
  );
  const applyEdit = useCallback(
    (e: Edit) => {
      if (id == null) return;
      setPhotoEdits(id, [...edits, e]);
      setRedo([]);
    },
    [id, edits, setPhotoEdits],
  );
  const undo = useCallback(() => {
    if (id == null) return;
    if (!edits.length) {
      if (saved) void undoSave([id]);
      return;
    }
    setRedo((r) => [...r, edits[edits.length - 1]]);
    setPhotoEdits(id, edits.slice(0, -1));
  }, [id, edits, saved, setPhotoEdits]);
  const redoOne = useCallback(() => {
    if (id == null || !redo.length) return;
    setPhotoEdits(id, [...edits, redo[redo.length - 1]]);
    setRedo((r) => r.slice(0, -1));
  }, [id, edits, redo, setPhotoEdits]);
  // Edit › Undo / Redo in the menu bar reach this history, and grey out with it.
  const canUndo = edits.length > 0 || saved;
  const canRedo = redo.length > 0;
  useEffect(() => {
    editHistory.undo = undo;
    editHistory.redo = redoOne;
    // Edit › Undo / Redo name what they do ("Undo Invert Colors", "Undo Save").
    useStore.setState({
      editCanUndo: canUndo,
      editCanRedo: canRedo,
      editUndoLabel: edits.length ? labelFor(edits[edits.length - 1]) : saved ? "Save" : null,
      editRedoLabel: redo.length ? labelFor(redo[redo.length - 1]) : null,
    });
  }, [undo, redoOne, canUndo, canRedo, edits, redo, saved]);
  return { edits, apply, applyEdit, undo, redo: redoOne, canRedo, canUndo, saved };
}
const EMPTY: Edit[] = [];

export function EditToolbar() {
  const id = useStore((s) => s.editId);
  const seq = useStore(selectEditorSequence);
  const startSlideshow = useStore((s) => s.startSlideshow);
  const compare = useStore((s) => s.compare);
  const setCompare = useStore((s) => s.setCompare);
  const edited = useStore((s) => id != null && (s.edits.get(id)?.length ?? 0) > 0);
  const idx = id != null ? seq.indexOf(id) : -1;
  const windowStart = Math.max(0, Math.min(idx - 4, seq.length - 9));
  const strip = seq.slice(windowStart, windowStart + 9);

  return (
    <div className="toolbar">
      <button className="tbtn" onClick={backToLibrary} title="Back to Library (Esc)">
        <BackIcon /> Back to Library
      </button>
      <button className="tbtn" disabled={!edited} onClick={() => id != null && savePictures([id])} title={`Save the changes to the file (${isMac ? "⌘S" : "Ctrl+S"})`}>
        <SaveIcon /> Save
      </button>
      <div className="filmstrip">
        <button className="tbtn" style={{ width: 92 }} onClick={() => startSlideshow(seq, Math.max(0, idx))} title="Play fullscreen slideshow">
          <PlayIcon /> Play
        </button>
        <button className="arrow" onClick={() => idx > 0 && editorGo(seq[idx - 1], -1)} title="Previous (←)">
          <ArrowIcon dir="left" />
        </button>
        <div className="strip">
          {strip.map((p) => (
            <StripThumb key={p} id={p} current={p === id} onClick={() => editorGo(p)} />
          ))}
        </div>
        <button className="arrow" onClick={() => idx < seq.length - 1 && editorGo(seq[idx + 1], 1)} title="Next (→)">
          <ArrowIcon dir="right" />
        </button>
      </div>
      <div className="compare-modes">
        <button className={`tbtn mode${compare === "a" ? " pressed" : ""}`} title="The edited picture" onClick={() => setCompare("a")}>
          A
        </button>
        <button className={`tbtn mode${compare === "ab" ? " pressed" : ""}`} title="Before and after, side by side" onClick={() => setCompare("ab")}>
          AB
        </button>
        <button
          className={`tbtn mode${compare === "aa" ? " pressed" : ""}`}
          title="Compare two pictures: this one stays on the left while you move to others"
          onClick={() => setCompare("aa")}
        >
          AA
        </button>
      </div>
    </div>
  );
}

function StripThumb({ id, current, onClick }: { id: number; current: boolean; onClick: () => void }) {
  const { src, style } = useThumbImage(id);
  return <img src={src} style={style} className={current ? "cur" : ""} onClick={onClick} alt="" draggable={false} onError={hideBroken} />;
}

/** Leave the editor, zooming the photo back to its thumbnail. */
export function backToLibrary() {
  // An effect still previewed in its panel is kept (and flies back as it looks).
  const p = editorPending.effect;
  if (p) {
    editorPending.effect = null;
    useStore.getState().setPhotoEdits(p.id, [...(useStore.getState().edits.get(p.id) ?? []), p.edit]);
  }
  const s = useStore.getState();
  const id = s.editId;
  const box = document.querySelector(".edit-photo") as HTMLElement | null;
  if (id != null && box) {
    const r = box.getBoundingClientRect();
    const edits = s.edits.get(id) ?? [];
    const thumb = flightThumb(id, edits);
    // Not rendered yet: no zoom, rather than flying the untouched picture.
    if (thumb) s.closeEditor({ photoId: id, src: thumb.src, from: { x: r.left, y: r.top, w: r.width, h: r.height }, filter: thumb.filter, rotate: render(edits).rotate });
    else s.closeEditor();
  } else {
    s.closeEditor();
  }
}

export default function EditView({ active }: { active: boolean }) {
  const id = useStore((s) => s.editId);
  const photo = usePhoto(id);
  const stack = useEditStack(id);
  const isVideo = useStore((s) => id != null && s.videos.has(id));
  const isPdf = useStore((s) => id != null && s.pdfs.has(id));
  const officeKind = useStore((s) => (id != null ? s.office.get(id) : undefined));
  const isAudio = useStore((s) => id != null && s.audio.has(id));

  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      if (menuOwnsShortcut(e)) return;
      const t = e.target as HTMLElement;
      if (t.tagName === "INPUT" && (t as HTMLInputElement).type !== "range") return;
      const s = useStore.getState();
      if (s.slideshow) return;
      const seq = selectEditorSequence(s);
      const i = s.editId != null ? seq.indexOf(s.editId) : -1;
      if (e.key === "Escape" && s.drawFace) s.setDrawFace(false);
      else if (e.key === "Escape") backToLibrary();
      else if (e.key === "ArrowRight" && i < seq.length - 1) editorGo(seq[i + 1], 1);
      else if (e.key === "ArrowLeft" && i > 0) editorGo(seq[i - 1], -1);
      else if (mod(e) && e.shiftKey && e.key.toLowerCase() === "z")
        stack.redo(); // ⇧⌘Z on Mac
      else if (mod(e) && e.key.toLowerCase() === "z") {
        if (!editorUndoDelete()) stack.undo();
      } else if (mod(e) && e.key.toLowerCase() === "y") stack.redo();
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active, stack]);

  // Modal tools (Crop / Straighten) take over the stage and left panel like Picasa's.
  const [tool, setTool] = useState<Tool>(null);
  // The picture the open tool belongs to (on switching pictures, the old tool is still up for one render).
  const toolPic = useRef(id);
  useEffect(() => {
    toolPic.current = id;
    setTool(null);
  }, [id]);
  editorPending.effect = tool?.kind === "effect" && id != null && toolPic.current === id ? { id, edit: tool.edit } : null;

  if (id == null) return null;
  if (officeKind != null)
    return <OfficeEditor id={id} kind={officeKind as 0 | 1 | 2} photo={photo} active={active} caption={<CaptionBar photo={photo} />} onBack={backToLibrary} />;
  if (isPdf) return <PdfEditor id={id} photo={photo} active={active} caption={<CaptionBar photo={photo} />} onBack={backToLibrary} />;
  if (isAudio) {
    return (
      <>
        <VideoPanel photo={photo} sound />
        <div className="edit-center">
          <AudioStage id={id} photo={photo} active={active} />
          <CaptionBar photo={photo} />
        </div>
      </>
    );
  }
  if (isVideo) {
    return (
      <>
        <VideoPanel photo={photo} />
        <div className="edit-center">
          <VideoStage id={id} photo={photo} active={active} />
          <CaptionBar photo={photo} />
        </div>
      </>
    );
  }
  /** Clicking an effect: tools open, effects with settings open their panel, auto fixes measure the
   *  picture first, everything else applies straight away. */
  const onEffect = async (op: string) => {
    const def = EFFECTS[op];
    if (TOOL_EFFECTS[op]) return startTool(TOOL_EFFECTS[op]);
    if (def?.params) {
      setTool({ kind: "effect", edit: { op, ...Object.fromEntries(def.params.map((p) => [p.key, p.def])) } });
      return;
    }
    if (LEVEL_OPS.has(op)) {
      try {
        const c = await renderToCanvas(photoUrl(id), stack.edits, 640, false);
        const lv = measureLevels(c, op !== "autoContrast", op === "lucky" ? 0.003 : 0.005);
        c.width = 0;
        stack.applyEdit({ op, lv });
      } catch {
        stack.apply(op);
      }
      return;
    }
    stack.apply(op, op === "pixelate" ? 1 : undefined);
  };
  /** Neutral Color Picker: make the clicked spot grey, which corrects the colour of the whole picture. */
  const pickNeutral = async (fx: number, fy: number) => {
    const c = await renderToCanvas(photoUrl(id), stack.edits, 1200, false);
    const ctx = c.getContext("2d", { willReadFrequently: true })!;
    const cx = Math.round(fx * (c.width - 1));
    const cy = Math.round(fy * (c.height - 1));
    const x0 = Math.max(0, cx - 3);
    const y0 = Math.max(0, cy - 3);
    const d = ctx.getImageData(x0, y0, Math.min(7, c.width - x0), Math.min(7, c.height - y0)).data;
    c.width = 0;
    let [r, g, b] = [0, 0, 0];
    for (let i = 0; i < d.length; i += 4) [r, g, b] = [r + d[i], g + d[i + 1], b + d[i + 2]];
    if (Math.min(r, g, b) < (d.length / 4) * 6) {
      notify("That spot is too dark to judge its colour. Click something light grey or white.");
      return;
    }
    const m = (r + g + b) / 3;
    const gain = [m / r, m / g, m / b].map((k) => Math.min(2, Math.max(0.5, k)));
    stack.applyEdit({ op: "neutral", g: gain });
    setTool(null);
  };
  const startTool = (t: ToolName) => {
    const r = render(stack.edits);
    // The box is drawn on the picture as you see it (turned), and stored on the unturned picture.
    if (t === "crop") setTool({ kind: "crop", rect: r.crop ? turnRect(r.crop, r.rotate) : null, aspect: null });
    else if (t === "straighten") setTool({ kind: "straighten", angle: r.straighten });
    else setTool(newPixelTool(t));
  };
  const applyTool = () => {
    if (tool && PIXEL_TOOLS.has(tool.kind)) {
      const e = toolEdit(tool as PixelTool);
      if (e) stack.applyEdit(e);
    } else if (tool?.kind === "crop") {
      const turn = render(stack.edits).rotate;
      if (tool.rect && (tool.rect[2] < 0.999 || tool.rect[3] < 0.999)) stack.apply("crop", undefined, turnRect(tool.rect, 360 - turn));
      // A box over the whole picture means "no crop".
      else if (render(stack.edits).crop) stack.apply("crop", undefined, undefined);
    } else if (tool?.kind === "straighten") stack.apply("straighten", tool.angle);
    else if (tool?.kind === "effect") stack.applyEdit(tool.edit);
    setTool(null);
  };

  return (
    <>
      {tool?.kind === "crop" ? (
        <CropPanel
          id={id}
          dims={turnedDims(uprightDims(photo, id), render(stack.edits).rotate)}
          turn={render(stack.edits).rotate}
          tool={tool}
          setTool={setTool}
          onApply={applyTool}
          onCancel={() => setTool(null)}
        />
      ) : tool && PIXEL_TOOLS.has(tool.kind) ? (
        <PixelToolPanel tool={tool as PixelTool} setTool={setTool} onApply={applyTool} onCancel={() => setTool(null)} />
      ) : tool?.kind === "effect" ? (
        <EffectPanel edit={tool.edit} onChange={(e) => setTool({ kind: "effect", edit: e })} onApply={applyTool} onCancel={() => setTool(null)} />
      ) : tool?.kind === "neutral" ? (
        <div className="edit-left tool-panel">
          <div className="tool-title">
            <span className="ico" />
            Neutral Color Picker
          </div>
          <p className="tool-help">Click something in the picture that should be grey or white — a wall, a shirt, a cloud. Its colour cast is removed from the whole picture.</p>
          <div className="tool-buttons">
            <span />
            <div className="row">
              <button className="tbtn" onClick={() => setTool(null)}>
                Cancel <span className="dot x">✕</span>
              </button>
            </div>
          </div>
        </div>
      ) : (
        <EditPanel id={id} photo={photo} stack={stack} onEffect={onEffect} onNeutral={() => setTool({ kind: "neutral" })} disabled={tool != null} />
      )}
      <div className="edit-center">
        <Stage id={id} photo={photo} edits={stack.edits} active={active} tool={tool} setTool={setTool} onNeutral={pickNeutral} />
        {tool?.kind === "straighten" && <StraightenBar tool={tool} setTool={setTool} onApply={applyTool} onCancel={() => setTool(null)} />}
        <CaptionBar photo={photo} />
      </div>
    </>
  );
}

const fmtBytes = (n: number) => (n >= 1 << 30 ? `${(n / (1 << 30)).toFixed(2)} GB` : n >= 1 << 20 ? `${(n / (1 << 20)).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`);
const hideBroken = (e: React.SyntheticEvent<HTMLImageElement>) => (e.currentTarget.style.visibility = "hidden");

/** Left panel for movies: there are no effects to apply, so it offers the file itself. */
function VideoPanel({ photo, sound }: { photo: Photo | null; sound?: boolean }) {
  return (
    <div className="edit-left">
      <div className="video-panel">
        <b>{photo?.name ?? ""}</b>
        {photo && (
          <span className="muted">
            {photo.width && !sound ? `${photo.width} × ${photo.height} · ` : ""}
            {fmtBytes(photo.size)}
          </span>
        )}
        <span className="muted">{sound ? "Sound files play here as they are; effects are for pictures only." : "Movies play here as they are; effects are for pictures only."}</span>
        <button className="tbtn" disabled={!photo} onClick={() => photo && api.openInDefaultApp(photo.path)}>
          Open in Default Player
        </button>
        <button className="tbtn" disabled={!photo} onClick={() => photo && revealItemInDir(photo.path)}>
          Locate on Disk
        </button>
      </div>
    </div>
  );
}

/** Plays a movie straight from disk (streamed in pieces). `/` plays or pauses, `,` and `.` jump 5 seconds. */
function VideoStage({ id, photo, active }: { id: number; photo: Photo | null; active: boolean }) {
  const ref = useRef<HTMLVideoElement>(null);
  const [failed, setFailed] = useState(false);
  const flight = useStore((s) => s.flight);
  useEffect(() => setFailed(false), [id]);
  useEffect(() => {
    if (flight) useStore.getState().endFlight();
  }, [flight]);
  useEffect(() => {
    if (!active) ref.current?.pause();
  }, [active]);
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      const v = ref.current;
      if (!v || (e.target as HTMLElement).tagName === "INPUT") return;
      if (e.key === "/") v.paused ? v.play() : v.pause();
      else if (e.key === ",") v.currentTime = Math.max(0, v.currentTime - 5);
      else if (e.key === ".") v.currentTime = Math.min(v.duration || 0, v.currentTime + 5);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active]);

  return (
    <div className="edit-stage video-stage" onDoubleClick={(e) => e.target === e.currentTarget && backToLibrary()}>
      {failed ? (
        <div className="video-fail">
          <img src={thumbUrl(id)} alt="" draggable={false} onError={hideBroken} />
          <span>This movie's format can't be played inside Picaluma.</span>
          <button className="tbtn" disabled={!photo} onClick={() => photo && api.openInDefaultApp(photo.path)}>
            Open in Default Player
          </button>
        </div>
      ) : (
        <video key={id} ref={ref} src={photoUrl(id)} poster={thumbUrl(id)} controls autoPlay={active} onError={() => setFailed(true)} />
      )}
    </div>
  );
}

/** Plays a sound file (MP3, WAV, or an MP4 / MOV without a picture) under its wave icon (streamed like a movie). `/` plays or pauses, `,` and `.` jump 5 seconds. */
function AudioStage({ id, photo, active }: { id: number; photo: Photo | null; active: boolean }) {
  const ref = useRef<HTMLAudioElement>(null);
  const [failed, setFailed] = useState(false);
  const flight = useStore((s) => s.flight);
  useEffect(() => setFailed(false), [id]);
  useEffect(() => {
    if (flight) useStore.getState().endFlight();
  }, [flight]);
  useEffect(() => {
    if (!active) ref.current?.pause();
  }, [active]);
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      const a = ref.current;
      if (!a || (e.target as HTMLElement).tagName === "INPUT") return;
      if (e.key === "/") a.paused ? a.play() : a.pause();
      else if (e.key === ",") a.currentTime = Math.max(0, a.currentTime - 5);
      else if (e.key === ".") a.currentTime = Math.min(a.duration || 0, a.currentTime + 5);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active]);

  return (
    <div className="edit-stage audio-stage" onDoubleClick={(e) => e.target === e.currentTarget && backToLibrary()}>
      <img src={thumbUrl(id)} alt="" draggable={false} onError={hideBroken} />
      <b className="audio-name">{photo?.name ?? ""}</b>
      {failed ? (
        <div className="audio-fail">
          <span>This sound file can't be played inside Picaluma.</span>
          <button className="tbtn" disabled={!photo} onClick={() => photo && api.openInDefaultApp(photo.path)}>
            Open in Default Player
          </button>
        </div>
      ) : (
        <audio key={id} ref={ref} src={photoUrl(id)} controls autoPlay={active} onError={() => setFailed(true)} />
      )}
    </div>
  );
}

/** The picture's pixel size as shown (width and height swapped for sideways camera pictures). */
function uprightDims(photo: Photo | null, id: number): [number, number] | null {
  if (!photo?.width || !photo.height) return null;
  const a = aspectCache.get(id);
  const sideways = a != null && a < 1 !== photo.width < photo.height;
  return sideways ? [photo.height, photo.width] : [photo.width, photo.height];
}

/** Width and height swapped when the picture is turned sideways. */
function turnedDims(d: [number, number] | null, turn: number): [number, number] | null {
  return d && (turn === 90 || turn === 270) ? [d[1], d[0]] : d;
}

/** While a tool is open the stage previews the photo without the edit being changed. */
function previewEdits(edits: Edit[], tool: Tool): Edit[] {
  if (!tool) return edits;
  if (tool.kind === "effect") return [...edits, tool.edit];
  if (tool.kind === "neutral") return edits;
  if (tool.kind === "crop") {
    // Crop › Preview: the picture as it will be cropped. Otherwise the whole picture, turned as you
    // see it, to draw the box on.
    const rest = edits.filter((e) => e.op !== "crop" && e.op !== "straighten");
    return tool.preview && tool.rect ? [...rest, { op: "crop", r: turnRect(tool.rect, 360 - render(edits).rotate) }] : rest;
  }
  const original = PIXEL_TOOLS.has(tool.kind) && worksOnOriginal(tool as PixelTool);
  if (original) return edits.filter((e) => e.op !== "crop" && e.op !== "rotate" && e.op !== "straighten");
  if (tool.kind !== "straighten") return edits;
  return [...edits.filter((e) => e.op !== "straighten"), { op: "straighten", v: tool.angle }];
}

function Stage({
  id,
  photo,
  edits,
  active,
  tool,
  setTool,
  onNeutral,
}: {
  id: number;
  photo: Photo | null;
  edits: Edit[];
  active: boolean;
  tool: Tool;
  setTool: (t: Tool) => void;
  onNeutral: (fx: number, fy: number) => void;
}) {
  const stageRef = useRef<HTMLDivElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const [stage, setStage] = useState({ w: 0, h: 0 });
  const [baseAspect, setBaseAspect] = useState<number | null>(null);
  const [fullReady, setFullReady] = useState(false);
  const flight = useStore((s) => s.flight);
  const endFlight = useStore((s) => s.endFlight);
  const shown = previewEdits(edits, tool);
  const r = render(shown);
  const rot90 = r.rotate === 90 || r.rotate === 270;
  // Ready before Back to Library, so the thumbnail is the edited picture from the first frame.
  const edited = useEditedThumb(id, edits, render(edits).rotate !== 0).url;

  useLayoutEffect(() => {
    const el = stageRef.current!;
    const ro = new ResizeObserver(() => setStage({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    setStage({ w: el.clientWidth, h: el.clientHeight });
    return () => ro.disconnect();
  }, []);

  // The cached thumbnail tells us the oriented aspect ratio instantly — no waiting on the full file.
  useLayoutEffect(() => {
    setFullReady(false);
    if (aspectCache.has(id)) return setBaseAspect(aspectCache.get(id)!);
    setBaseAspect(null);
    const img = new Image();
    img.src = thumbUrl(id);
    const done = () => {
      aspectCache.set(id, img.naturalWidth / img.naturalHeight);
      setBaseAspect(img.naturalWidth / img.naturalHeight);
    };
    if (img.complete && img.naturalWidth) done();
    else img.onload = done;
    // A saved crop changes the picture's shape: measure it again after Save / Undo Save.
  }, [id, photoVersion(id)]); // eslint-disable-line react-hooks/exhaustive-deps

  // Prefer the cache during render so the very first frame for a new photo has the right shape.
  const aspectNow = aspectCache.get(id) ?? baseAspect;
  const cropKey = r.crop?.join(",");
  // Before and after: the stage splits in two (not while a tool is open).
  const mode = useStore((s) => s.compare);
  const pin = useStore((s) => s.comparePin);
  const pinEdits = useStore((s) => (pin != null ? s.edits.get(pin) : undefined));
  // AA: the pinned picture on the left at once; the right side follows as you move to others.
  const pair = mode === "aa" && pin != null ? pin : null;
  const compare = !tool && (mode === "ab" || pair != null);
  const pinPreview = usePixelPreview(pair ?? id, pinEdits ?? [], pair != null);
  const halfW = compare ? (stage.w - STAGE_PAD) / 2 : stage.w;
  // The picture's real pixel size as shown: cropped part, turned.
  const real = useMemo((): [number, number] | null => {
    const d = uprightDims(photo, id);
    if (!d) return null;
    const [, , cw, ch] = r.crop ?? [0, 0, 1, 1];
    return turnedDims([d[0] * cw, d[1] * ch], r.rotate);
  }, [photo, id, cropKey, r.rotate]); // eslint-disable-line react-hooks/exhaustive-deps
  const box = useMemo(() => {
    if (!aspectNow || !stage.w) return null;
    const aspect = displayAspect(aspectNow, r);
    const maxW = halfW - STAGE_PAD * 2;
    const maxH = stage.h - STAGE_PAD * 2;
    // Don't upscale small pictures (or small crops) past their real pixel size, as in Picasa.
    const natW = real ? real[0] : Infinity;
    let w = Math.min(maxW, natW);
    let h = w / aspect;
    if (h > maxH) {
      h = maxH;
      w = h * aspect;
    }
    return { x: compare ? halfW + STAGE_PAD / 2 + (halfW - w) / 2 : (stage.w - w) / 2, y: (stage.h - h) / 2, w, h };
  }, [aspectNow, stage, rot90, real, cropKey, compare]); // eslint-disable-line react-hooks/exhaustive-deps
  const before = useMemo(() => {
    if (!compare || !aspectNow || !stage.w) return null;
    const maxW = halfW - STAGE_PAD * 2;
    const maxH = stage.h - STAGE_PAD * 2;
    let w = maxW;
    let h = w / aspectNow;
    if (h > maxH) {
      h = maxH;
      w = h * aspectNow;
    }
    return { x: (halfW - w) / 2, y: (stage.h - h) / 2, w, h };
  }, [compare, aspectNow, stage, halfW]);

  // Zoom in from the thumbnail that was double-clicked.
  useLayoutEffect(() => {
    if (!active || !flight || flight.photoId !== id || !box || !boxRef.current) return;
    const el = boxRef.current;
    const to = el.getBoundingClientRect();
    const from = flight.from;
    const anim = el.animate([{ transform: `translate(${from.x - to.left}px, ${from.y - to.top}px) scale(${from.w / to.width}, ${from.h / to.height})` }, { transform: "none" }], {
      duration: 230,
      easing: "cubic-bezier(0.2, 0.8, 0.2, 1)",
    });
    anim.onfinish = anim.oncancel = () => endFlight();
  }, [flight?.nonce, box != null, active]); // eslint-disable-line react-hooks/exhaustive-deps

  // After a Delete, the next picture grows into the deleted one's place.
  useLayoutEffect(() => {
    if (active && box && boxRef.current && !slideInArrival(boxRef.current, id)) zoomInArrival(boxRef.current, id);
  }, [id, box != null, active]); // eslint-disable-line react-hooks/exhaustive-deps

  // Rotating (and its Undo / Redo) turns the picture into its new place. A canvas rendering (crop,
  // pixel effects) is drawn again for the new rotation; until it is, the old one is shown turned.
  const lastTurn = useRef<{ id: number; rot: number; w: number; h: number } | null>(null);
  const [held, setHeld] = useState<{ url: string; turn: number } | null>(null);
  const lastShowing = useRef<string | null>(null);
  useLayoutEffect(() => {
    const prev = lastTurn.current;
    if (!box) return;
    lastTurn.current = { id, rot: r.rotate, w: box.w, h: box.h };
    if (!active || !prev || prev.id !== id || prev.rot === r.rotate || !boxRef.current) return;
    const turn = turnBetween(prev.rot, r.rotate);
    const showing = preview ?? standIn;
    if (showing && showing === lastShowing.current) setHeld((h) => ({ url: showing, turn: (h && h.url === showing ? h.turn : 0) + turn }));
    // Turned back by the same angle, the new box must look as big as the old one did.
    turnIn(boxRef.current, turn, Math.abs(turn) === 90 ? prev.w / box.h : prev.w / box.w);
  }, [id, r.rotate, box, active]); // eslint-disable-line react-hooks/exhaustive-deps
  useLayoutEffect(() => {
    lastShowing.current = preview ?? standIn;
  });

  // Zoom (↑/↓, Page Up/Down, +/−, wheel; 0 fits, 1 is actual size) and drag to pan. Tools work on the fitted view.
  // The zoom level lives in the store (the tray's zoom slider sets it, as in Picasa); the pan is here.
  const zStore = useStore((s) => s.editZoom);
  const [pan, setPan] = useState({ x: 0, y: 0, z: 1 });
  const zoom: Zoom = !tool && zStore > 1 ? { z: zStore, x: (pan.x * zStore) / pan.z, y: (pan.y * zStore) / pan.z } : FIT;
  const zoomRef = useRef(zoom);
  zoomRef.current = zoom;
  const setZoom = useCallback((v: Zoom | ((cur: Zoom) => Zoom)) => {
    const next = typeof v === "function" ? v(zoomRef.current) : v;
    zoomRef.current = next;
    setPan({ x: next.x, y: next.y, z: next.z });
    useStore.getState().setEditZoom(next.z);
  }, []);
  const [dragging, setDragging] = useState(false);
  const wheelAcc = useRef(0);
  useEffect(() => setZoom(FIT), [id, tool != null]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => () => useStore.getState().setEditZoom(1), []);
  // Actual size = one picture pixel per screen pixel (not per CSS pixel on a scaled display).
  const actual = real && box ? Math.max(real[0], real[1]) / (Math.max(box.w, box.h) * (window.devicePixelRatio || 1)) : 1;
  useEffect(() => useStore.setState({ editActual: Math.max(1, actual) }), [actual]);
  const clampPan = useCallback(
    (zm: Zoom): Zoom => {
      if (zm.z <= 1 || !box) return FIT;
      const mx = Math.max(0, (box.w * zm.z - stage.w) / 2 + STAGE_PAD);
      const my = Math.max(0, (box.h * zm.z - stage.h) / 2 + STAGE_PAD);
      return { z: zm.z, x: Math.max(-mx, Math.min(mx, zm.x)), y: Math.max(-my, Math.min(my, zm.y)) };
    },
    [box, stage],
  );
  const placed = clampPan(zoom); // the slider changes the zoom without knowing the pan's limits
  const zoomTo = useCallback((z: number) => setZoom((cur) => clampPan({ z, x: (cur.x * z) / cur.z, y: (cur.y * z) / cur.z })), [clampPan]);
  const zoomStep = useCallback(
    (dir: 1 | -1) =>
      setZoom((cur) => {
        const z = dir > 0 ? (ZOOMS.find((v) => v > cur.z + 0.01) ?? cur.z) : ([...ZOOMS].reverse().find((v) => v < cur.z - 0.01) ?? 1);
        return clampPan({ z, x: (cur.x * z) / cur.z, y: (cur.y * z) / cur.z });
      }),
    [clampPan],
  );
  useEffect(() => {
    if (!active || tool) return;
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || mod(e) || e.altKey || useStore.getState().slideshow) return;
      if (e.key === "ArrowUp" || e.key === "PageUp" || e.key === "+" || e.key === "=") zoomStep(1);
      else if (e.key === "ArrowDown" || e.key === "PageDown" || e.key === "-" || e.key === "_") zoomStep(-1);
      else if (e.key === "0") setZoom(FIT);
      else if (e.key === "1") zoomTo(Math.max(1, actual));
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active, tool, zoomStep, zoomTo, actual]);
  // As in Picasa: the wheel goes to the next (down) or previous (up) picture; Ctrl+wheel (a
  // trackpad pinch on Mac) zooms. One notch moves one picture.
  const wheelAt = useRef(0);
  const swipe = useRef({ x: 0, lock: 0 });
  const onWheel = (e: React.WheelEvent) => {
    if (tool) return;
    const zooming = e.ctrlKey || e.metaKey;
    // A sideways two-finger swipe (trackpad) goes to the next or previous picture, once per swipe.
    if (!zooming && Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
      if (zoom.z > 1) return;
      const now = performance.now();
      const sw = swipe.current;
      if (now < sw.lock) {
        sw.lock = now + 200; // the swipe's momentum is still coming in
        return;
      }
      sw.x += e.deltaX;
      if (Math.abs(sw.x) < 70) return;
      const dir = sw.x > 0 ? 1 : -1;
      sw.x = 0;
      sw.lock = now + 200;
      const seq = selectEditorSequence(useStore.getState());
      const next = seq[seq.indexOf(id) + dir];
      if (next != null) editorGo(next, dir);
      return;
    }
    wheelAcc.current += e.deltaY;
    if (Math.abs(wheelAcc.current) < 60) return;
    const down = wheelAcc.current > 0;
    wheelAcc.current = 0;
    if (zooming) return zoomStep(down ? -1 : 1);
    const now = performance.now();
    if (now - wheelAt.current < 250) return;
    wheelAt.current = now;
    const s = useStore.getState();
    const seq = selectEditorSequence(s);
    const next = seq[seq.indexOf(id) + (down ? 1 : -1)];
    if (next != null) editorGo(next, down ? 1 : -1);
  };
  const onPanStart = (e: React.MouseEvent) => {
    if (!tool && zoom.z <= 1 && e.button === 0) return swipeStart(e);
    if (tool || zoom.z <= 1 || e.button !== 0) return;
    e.preventDefault();
    const start = { mx: e.clientX, my: e.clientY, ...zoom };
    setDragging(true);
    const move = (ev: MouseEvent) => setZoom(clampPan({ z: start.z, x: start.x + ev.clientX - start.mx, y: start.y + ev.clientY - start.my }));
    const up = () => {
      setDragging(false);
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  };

  // Not zoomed in: drag the picture sideways to go to the next or previous one (it follows the mouse).
  const swipeStart = (e: React.MouseEvent) => {
    const el = boxRef.current;
    if (!el) return;
    const x0 = e.clientX;
    const y0 = e.clientY;
    let dx = 0;
    const follow = useStore.getState().effects;
    const move = (ev: MouseEvent) => {
      dx = ev.clientX - x0;
      if (follow && Math.abs(dx) > 6) el.style.translate = `${dx * 0.6}px 0px`;
    };
    const up = (ev: MouseEvent) => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
      const dir = dx < 0 ? 1 : -1;
      const seq = selectEditorSequence(useStore.getState());
      const next = Math.abs(dx) > 70 && Math.abs(dx) > Math.abs(ev.clientY - y0) * 1.5 ? seq[seq.indexOf(id) + dir] : undefined;
      if (next != null) return editorGo(next, dir);
      if (!el.style.translate) return;
      const back = el.animate([{ translate: el.style.translate }, { translate: "0px 0px" }], { duration: 180, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" });
      el.style.translate = "";
      void back;
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  };

  // Pixel effects (and crops) are drawn on a canvas from the picture at a size that stays sharp on
  // screen: a small crop of a big picture uses more of it, and zooming in draws it again bigger.
  const part = r.crop ? Math.max(r.crop[2], r.crop[3]) : 1;
  const need = box ? (Math.max(box.w, box.h) * zoom.z * (window.devicePixelRatio || 1)) / part : 2000;
  const preview = usePixelPreview(id, shown, hasPixelOps(shown), Math.min(6000, Math.max(2000, Math.ceil(need / 1000) * 1000)));
  // Until that drawing is ready, the edited thumbnail stands in (never the uncropped picture).
  const standIn = !preview && hasPixelOps(shown) && shown === edits && !r.frame ? edited : null;
  const frameClass = r.frame ? ` frame-${r.frame}` : "";
  // The old rendering, turned, while the new rotation's is being drawn.
  const hold = held && held.url === (preview ?? standIn) && ((held.turn % 360) + 360) % 360 !== 0 ? held : null;
  const swapHeld = hold != null && Math.abs(hold.turn) % 180 === 90;
  const heldStyle: React.CSSProperties | undefined =
    hold && box
      ? {
          inset: "auto",
          left: "50%",
          top: "50%",
          width: swapHeld ? box.h : box.w,
          height: swapHeld ? box.w : box.h,
          transform: `translate(-50%, -50%) rotate(${hold.turn}deg)`,
        }
      : undefined;
  const innerW = box ? (rot90 ? box.h : box.w) : 0;
  const innerH = box ? (rot90 ? box.w : box.h) : 0;
  const inner: React.CSSProperties = box
    ? {
        position: "absolute",
        left: "50%",
        top: "50%",
        width: innerW,
        height: innerH,
        overflow: "hidden",
        transform: `translate(-50%, -50%) rotate(${r.rotate}deg)`,
        filter: r.filter || undefined,
      }
    : {};
  const imgStyle: React.CSSProperties = {
    objectViewBox: cropViewBox(r.crop),
    transform: r.straighten ? `rotate(${r.straighten}deg) scale(${straightenScale(r.straighten, innerW / Math.max(1, innerH))})` : undefined,
  } as React.CSSProperties;

  return (
    <div
      className={`edit-stage${zoom.z > 1 ? " zoomed" : ""}${dragging ? " dragging" : ""}`}
      ref={stageRef}
      onDoubleClick={tool ? undefined : backToLibrary}
      onWheel={onWheel}
      onMouseDown={onPanStart}
      onContextMenu={(e) => {
        // The picture's right-click menu, as in the library.
        e.preventDefault();
        if (tool) return;
        const s = useStore.getState();
        s.selectOnly([id]);
        s.openContextMenu({ x: e.clientX, y: e.clientY, kind: "photo" });
      }}
    >
      <div className="zoom-layer" style={placed.z > 1 ? { transform: `translate(${placed.x}px, ${placed.y}px) scale(${placed.z})` } : undefined}>
        {before && pair == null && (
          <div className="edit-photo before" style={{ left: before.x, top: before.y, width: before.w, height: before.h }}>
            <img src={thumbUrl(id)} alt="" draggable={false} />
            <img className="full ready" src={photoUrl(id)} alt="" draggable={false} />
            <span className="compare-label">Before</span>
          </div>
        )}
        {pair != null && stage.w > 0 && (
          <div className="aa-pane" style={{ width: halfW }}>
            <img src={pinPreview ?? thumbUrl(pair)} alt="" draggable={false} />
            <span className="compare-label">Pinned</span>
          </div>
        )}
        {box && compare && (
          <span className="compare-label after" style={{ left: box.x + 8, top: box.y + box.h - 26 }}>
            {pair == null ? "After" : pair === id ? "Now go to another picture (← → or the strip) to compare" : "This picture"}
          </span>
        )}
        {box && (
          <div ref={boxRef} className={`edit-photo${frameClass}`} style={{ left: box.x, top: box.y, width: box.w, height: box.h, transformOrigin: "0 0" }}>
            {preview || standIn ? (
              // Pixel effects: a canvas rendering of the whole edit stack (crop, rotation and filters included).
              <img className="pixel-preview" src={(preview ?? standIn)!} style={heldStyle} alt="" draggable={false} />
            ) : (
              <div style={inner}>
                <img src={thumbUrl(id)} style={imgStyle} alt="" draggable={false} />
                <img key={id} className={`full${fullReady ? " ready" : ""}`} src={photoUrl(id)} style={imgStyle} onLoad={() => setFullReady(true)} alt="" draggable={false} />
              </div>
            )}
            {(!tool || PIXEL_TOOLS.has(tool.kind)) && <Overlays r={r} drawn={!!preview} />}
            {!tool && <FaceLayer id={id} r={r} />}
            {tool?.kind === "neutral" && (
              <div
                className="neutral-layer"
                onMouseDown={(e) => {
                  e.stopPropagation();
                  const b = e.currentTarget.getBoundingClientRect();
                  onNeutral((e.clientX - b.left) / b.width, (e.clientY - b.top) / b.height);
                }}
              />
            )}
            {tool && PIXEL_TOOLS.has(tool.kind) && <PixelToolOverlay tool={tool as PixelTool} setTool={setTool} />}
            {tool?.kind === "straighten" && <div className="straighten-grid" />}
            {tool?.kind === "crop" && !tool.preview && box && <CropOverlay tool={tool} setTool={setTool} aspect={box.w / box.h} />}
          </div>
        )}
      </div>
      {zoom.z > 1 && (
        <button className="zoom-badge" title="Fit to window (0)" onMouseDown={(e) => e.stopPropagation()} onClick={() => setZoom(FIT)}>
          {Math.round((zoom.z / actual) * 100)}% · Fit
        </button>
      )}
    </div>
  );
}

/**
 * People in Edit view: boxes and names on the faces while the People panel is open, and
 * "Add a person manually" — drag a box around a face Picaluma missed.
 */
function FaceLayer({ id, r }: { id: number; r: ReturnType<typeof render> }) {
  const show = useStore((s) => s.showProps && s.sidePanel === "people");
  const drawFace = useStore((s) => s.drawFace);
  const hover = useStore((s) => s.hoverFace);
  const faces = usePhotoFaces(show || drawFace ? id : null);
  const [drag, setDrag] = useState<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  useEffect(() => () => useStore.getState().setDrawFace(false), [id]);
  // Face positions are on the uncropped, unrotated picture.
  const plain = r.rotate === 0 && !r.crop && !r.straighten;
  useEffect(() => {
    if (drawFace && !plain) {
      useStore.getState().setDrawFace(false);
      notify("Undo the crop, rotation or straightening first to tag faces in this picture.");
    }
  }, [drawFace, plain]);
  if (!plain || (!show && !drawFace)) return null;
  const pct = (v: number) => `${(v * 100).toFixed(3)}%`;
  const box = (x: number, y: number, w: number, h: number) => ({ left: pct(x), top: pct(y), width: pct(w), height: pct(h) });
  const onDown = (e: React.MouseEvent<HTMLDivElement>) => {
    if (!drawFace || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const el = e.currentTarget.getBoundingClientRect();
    const at = (ev: { clientX: number; clientY: number }) => ({
      x: Math.min(1, Math.max(0, (ev.clientX - el.left) / el.width)),
      y: Math.min(1, Math.max(0, (ev.clientY - el.top) / el.height)),
    });
    const a = at(e);
    setDrag({ x0: a.x, y0: a.y, x1: a.x, y1: a.y });
    const move = (ev: MouseEvent) => {
      const b = at(ev);
      setDrag({ x0: a.x, y0: a.y, x1: b.x, y1: b.y });
    };
    const up = async (ev: MouseEvent) => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
      const b = at(ev);
      setDrag(null);
      const rect = { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(b.x - a.x), h: Math.abs(b.y - a.y) };
      if (rect.w < 0.01 || rect.h < 0.01) return;
      const name = await askText("Who is this? (leave empty to name later)", "", "Add");
      if (name == null) return;
      await api.addFace(id, rect, name.trim() || null);
      useStore.getState().setDrawFace(false);
      await useStore.getState().loadSnapshot();
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  };
  return (
    <div className={`face-layer${drawFace ? " drawing" : ""}`} onMouseDown={onDown} onDoubleClick={(e) => drawFace && e.stopPropagation()}>
      {show &&
        faces.map((f) => (
          <div key={f.id} className={`face-box${hover?.id === f.id ? " hot" : ""}${f.state === 2 ? " suggested" : ""}`} style={box(f.x, f.y, f.w, f.h)}>
            {f.name && <span>{f.state === 2 ? `${f.name}?` : f.name}</span>}
          </div>
        ))}
      {drag && <div className="face-box hot" style={box(Math.min(drag.x0, drag.x1), Math.min(drag.y0, drag.y1), Math.abs(drag.x1 - drag.x0), Math.abs(drag.y1 - drag.y0))} />}
      {drawFace && <div className="face-hint">Drag a box around the face · Esc to cancel</div>}
    </div>
  );
}

/** CSS overlays for display; `drawn` when the canvas preview already painted the vignette and tints. */
function Overlays({ r, drawn = false }: { r: ReturnType<typeof render>; drawn?: boolean }) {
  return (
    <>
      {!drawn && r.vignette > 0 && <div className="fx-overlay" style={{ background: `radial-gradient(ellipse at center, rgba(0,0,0,0) 45%, rgba(0,0,0,${r.vignette}) 100%)` }} />}
      {!drawn && r.overlays.includes("gradTint") && <div className="fx-overlay" style={{ background: "linear-gradient(rgba(255,140,40,0.35), rgba(255,140,40,0) 60%)" }} />}
      {!drawn && r.overlays.includes("cinemascope") && (
        <div className="fx-overlay" style={{ background: "linear-gradient(#000 12%, transparent 12%, transparent 88%, #000 88%)" }} />
      )}
      {r.overlays.includes("grain") && (
        <div
          className="fx-overlay"
          style={{
            opacity: 0.18,
            mixBlendMode: "overlay",
            backgroundImage:
              "url(\"data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='160' height='160'><filter id='n'><feTurbulence type='fractalNoise' baseFrequency='0.9' numOctaves='2'/></filter><rect width='100%' height='100%' filter='url(%23n)'/></svg>\")",
          }}
        />
      )}
    </>
  );
}

function CaptionBar({ photo }: { photo: Photo | null }) {
  const [text, setText] = useState("");
  useEffect(() => setText(photo?.caption ?? ""), [photo]);
  return (
    <div className="caption-bar">
      <input
        value={text}
        placeholder="Make a caption!"
        onChange={(e) => setText(e.target.value)}
        onBlur={() => photo && text !== photo.caption && api.setCaption(photo.id, text).then(() => (photo.caption = text))}
        onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
      />
    </div>
  );
}

type Stack = ReturnType<typeof useEditStack>;

function EditPanel({
  id,
  photo,
  stack,
  onEffect,
  onNeutral,
  disabled,
}: {
  id: number;
  photo: Photo | null;
  stack: Stack;
  onEffect: (op: string) => void;
  onNeutral: () => void;
  disabled: boolean;
}) {
  // Remembered across tools (the panel is replaced while a tool is open).
  const [tab, setTabState] = useState(lastTab);
  const setTab = (t: string) => {
    lastTab = t;
    setTabState(t);
  };
  const tabIcons: Record<string, React.ReactNode> = {
    fixes: <WrenchIcon />,
    tuning: <SunIcon />,
    fx1: <BrushIcon />,
    fx2: <BrushIcon color="#3f8f2f" />,
    fx3: <BrushIcon color="#2f7fbf" />,
  };
  const t = TABS.find((x) => x.id === tab)!;
  const lastLabel = stack.edits.length ? labelFor(stack.edits[stack.edits.length - 1]) : "";

  return (
    <div className="edit-left">
      <div className="edit-tabs">
        {TABS.map((x) => (
          <div key={x.id} className={`edit-tab${tab === x.id ? " active" : ""}`} title={x.title} onClick={() => setTab(x.id)}>
            {tabIcons[x.id]}
          </div>
        ))}
      </div>
      {tab === "fixes" && (
        <>
          <div className="fixes-grid">
            {t.effects.map((e) => {
              const def = EFFECTS[e];
              return (
                <button
                  key={e}
                  className="fix-btn"
                  disabled={def.todo || disabled}
                  title={
                    def.todo
                      ? `${def.label}
Coming soon`
                      : EFFECT_TIPS[e]
                        ? `${def.label}
${EFFECT_TIPS[e]}`
                        : def.label
                  }
                  onClick={() => onEffect(e)}
                >
                  <span className="ico">
                    <FixIcon op={e} />
                  </span>
                  <span className="lbl">{def.label}</span>
                </button>
              );
            })}
          </div>
          <SliderRow label="Fill Light" op="fillLight" stack={stack} />
        </>
      )}
      {tab === "tuning" && (
        <div style={{ paddingTop: 10 }}>
          <SliderRow label="Fill Light" op="fillLight" stack={stack} />
          <SliderRow label="Highlights" op="highlights" stack={stack} />
          <SliderRow label="Shadows" op="shadows" stack={stack} />
          <SliderRow label="Color Temperature" op="temp" stack={stack} min={-1} />
          <div className="slider-block">
            <button className="tbtn" disabled={disabled} onClick={onNeutral} title="Click something grey or white to remove a colour cast">
              Neutral Color Picker…
            </button>
          </div>
        </div>
      )}
      {t.effects.length > 0 && tab !== "fixes" && (
        <div className="fx-grid">
          {t.effects.map((e) => {
            const def = EFFECTS[e];
            const r = render([{ op: e }]);
            const count = stack.edits.filter((x) => x.op === e).length;
            return (
              <div
                key={e}
                className={`fx-tile${def.todo ? " todo" : ""}`}
                title={def.todo ? `${def.label} — coming soon` : def.label}
                onClick={() => !def.todo && !disabled && onEffect(e)}
              >
                <div className="preview">
                  <img src={thumbUrl(id)} style={{ filter: r.filter || undefined }} alt="" />
                  <Overlays r={r} />
                </div>
                <span className="lbl">{def.label}</span>
                {count > 0 && <span className="count">{count}</span>}
              </div>
            );
          })}
        </div>
      )}
      <div className="undo-row">
        <button
          className="tbtn"
          disabled={!stack.canUndo}
          onClick={stack.undo}
          title={stack.edits.length || !stack.saved ? "Ctrl+Z" : "Put the original back, with its edits (File › Undo Save)"}
        >
          {stack.edits.length ? `Undo ${lastLabel}` : stack.saved ? "Undo Save" : "Undo"}
        </button>
        <button className="tbtn" disabled={!stack.canRedo} onClick={stack.redo} title="Ctrl+Y">
          Redo
        </button>
      </div>
      <Histogram id={id} photo={photo} edits={stack.edits} />
    </div>
  );
}

/** Picasa's colour choices for tints and filters, plus any colour. */
const SWATCHES = ["#5b8fd0", "#3fa34d", "#e2b13c", "#ff8c28", "#d9443a", "#a855c8", "#ffffff", "#000000"];

/** An effect's settings, previewed live on the picture until Apply (Picasa's effect panels). */
function EffectPanel({ edit, onChange, onApply, onCancel }: { edit: Edit; onChange: (e: Edit) => void; onApply: () => void; onCancel: () => void }) {
  const def = EFFECTS[edit.op];
  const set = (p: Param, value: number | string) => onChange({ ...edit, [p.key]: value });
  return (
    <div className="edit-left tool-panel">
      <div className="tool-title">
        <span className="ico" />
        {def.label}
      </div>
      {def.params?.map((p) =>
        p.key === "c" ? (
          <div key={p.key} className="tool-field">
            {p.label}
            <span className="swatches">
              {SWATCHES.map((c) => (
                <button key={c} className={`swatch${edit.c === c ? " on" : ""}`} style={{ background: c }} title={c} onClick={() => set(p, c)} />
              ))}
              <input type="color" className="color-pick" value={edit.c ?? p.def} title="Any colour" onChange={(e) => set(p, e.target.value)} />
            </span>
          </div>
        ) : (
          <label key={p.key} className="tool-field">
            {p.label}
            <input
              type="range"
              className="slider"
              min={p.min ?? 0}
              max={1}
              step={0.01}
              value={(edit[p.key] as number | undefined) ?? p.def}
              onChange={(e) => set(p, Number(e.target.value))}
            />
          </label>
        ),
      )}
      <div className="tool-buttons">
        <button className="tbtn" onClick={() => onChange({ op: edit.op, ...Object.fromEntries((def.params ?? []).map((p) => [p.key, p.def])) })}>
          Reset
        </button>
        <div className="row">
          <button className="tbtn apply" onClick={onApply}>
            Apply <span className="dot ok">✓</span>
          </button>
          <button className="tbtn" onClick={onCancel}>
            Cancel <span className="dot x">✕</span>
          </button>
        </div>
      </div>
    </div>
  );
}

function labelFor(e: Edit) {
  if (e.op === "rotate") return "Rotate";
  return EFFECTS[e.op]?.label ?? e.op;
}

function SliderRow({ label, op, stack, min = 0 }: { label: string; op: string; stack: Stack; min?: number }) {
  const value = sliderValue(stack.edits, op, 0);
  return (
    <div className="slider-block">
      <label>{label}</label>
      <input type="range" min={min} max={1} step={0.01} value={value} onChange={(e) => stack.apply(op, Number(e.target.value))} />
    </div>
  );
}

function Histogram({ id, photo, edits }: { id: number; photo: Photo | null; edits: Edit[] }) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const key = JSON.stringify(edits);

  useEffect(() => {
    let live = true;
    // The real rendering (pixel effects included) of the thumbnail: small, so it's quick.
    const timer = setTimeout(async () => {
      let data: Uint8ClampedArray;
      try {
        const src = await renderToCanvas(thumbUrl(id), edits, 128, false);
        data = src.getContext("2d", { willReadFrequently: true })!.getImageData(0, 0, src.width, src.height).data;
        src.width = 0;
      } catch {
        return;
      }
      const c = canvasRef.current;
      if (!live || !c) return;
      const bins = [new Array(64).fill(0), new Array(64).fill(0), new Array(64).fill(0)];
      for (let i = 0; i < data.length; i += 4) {
        bins[0][data[i] >> 2]++;
        bins[1][data[i + 1] >> 2]++;
        bins[2][data[i + 2] >> 2]++;
      }
      // Scale to the tallest bar between the ends, so clipped black or white doesn't flatten the rest.
      const max = Math.max(1, ...bins.flatMap((b) => b.slice(1, 63)));
      const ctx = c.getContext("2d")!;
      c.width = 256;
      c.height = 60;
      ctx.clearRect(0, 0, 256, 60);
      ctx.globalCompositeOperation = "multiply";
      const colors = ["rgba(240,90,90,0.75)", "rgba(90,200,90,0.75)", "rgba(100,120,240,0.75)"];
      bins.forEach((b, ci) => {
        ctx.fillStyle = colors[ci];
        ctx.beginPath();
        ctx.moveTo(0, 60);
        b.forEach((v, i) => ctx.lineTo(i * 4, 60 - Math.min(1, v / max) * 58));
        ctx.lineTo(256, 60);
        ctx.fill();
      });
    }, 120);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [id, key]); // eslint-disable-line react-hooks/exhaustive-deps

  const ex = new Map(photo?.exif ?? []);
  const camera = [ex.get("Camera Make"), ex.get("Camera Model")].filter(Boolean).join(" ");
  return (
    <div className="histo">
      <h4>Histogram &amp; Camera Information</h4>
      <canvas ref={canvasRef} />
      <div className="cam">
        <span>{camera || "No camera information"}</span>
        <span>{ex.get("Exposure Time") ?? ""}</span>
        <span>{ex.get("Focal Length") ? `Focal Length: ${ex.get("Focal Length")}` : ""}</span>
        <span>{ex.get("F Number") ?? ""}</span>
        <span>{ex.get("Focal Length in 35mm Film") ? `(35mm equivalent: ${ex.get("Focal Length in 35mm Film")})` : ""}</span>
        <span>{ex.get("ISO") ? `ISO: ${ex.get("ISO")}` : ""}</span>
      </div>
    </div>
  );
}
