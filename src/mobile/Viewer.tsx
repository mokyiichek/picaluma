import { CSSProperties, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { api, Photo, photoUrl, thumbUrl } from "../api";
import { render } from "../effects";
import { fmtBytes, fmtDateTime } from "../format";
import { selectEditorSequence, useStore } from "../store";
import { BackIcon, InfoIcon, PlayIcon, RotateIcon, StarIcon } from "../components/Icons";
import { rotatePictures } from "./MobileTray";
import { sources } from "./sources";

const EASE = "cubic-bezier(0.2, 0.8, 0.2, 1)";
const MS = 220;
const MAX_ZOOM = 6;
/** Space between two pictures while swiping. */
const GAP = 24;
const STRIP = 52;

/** One picture, full screen: swipe for the next, pinch or double-tap to zoom, pull down to close. */
export default function Viewer() {
  const id = useStore((s) => s.editId)!;
  const seq = useStore(selectEditorSequence);
  const starred = useStore((s) => s.starred.has(id));
  const [bare, setBare] = useState(false);
  const [info, setInfo] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [zoomed, setZoomed] = useState(false);
  const stage = useRef<HTMLDivElement>(null);
  const track = useRef<HTMLDivElement>(null);
  const at = seq.indexOf(id);
  const prev = seq[at - 1];
  const next = seq[at + 1];
  const view = useRef({ k: 1, x: 0, y: 0 });

  const current = () => track.current?.querySelector<HTMLElement>("[data-current]") ?? null;
  const apply = (anim = false) => {
    const el = current();
    if (!el) return;
    const { k, x, y } = view.current;
    el.style.transition = anim ? `transform ${MS}ms ${EASE}` : "none";
    el.style.transform = `translate3d(${x}px, ${y}px, 0) scale(${k})`;
  };
  const go = useCallback((to: number | undefined) => to != null && useStore.getState().setEditId(to), []);

  // The new picture starts whole and in the middle.
  useLayoutEffect(() => {
    view.current = { k: 1, x: 0, y: 0 };
    setZoomed(false);
    const t = track.current!;
    t.style.transition = "none";
    t.style.transform = "translate3d(0, 0, 0)";
    apply();
  }, [id]); // eslint-disable-line react-hooks/exhaustive-deps

  // Grows out of its thumbnail and shrinks back into it.
  const cellRect = (photo: number) => document.querySelector(`[data-cell="${photo}"]`)?.getBoundingClientRect();
  const zoomFrom = (photo: number) => {
    const r = cellRect(photo);
    const s = stage.current!.getBoundingClientRect();
    if (!r) return "scale(0.9)";
    const k = Math.max(r.width / s.width, 0.12);
    return `translate(${r.left + r.width / 2 - s.left - s.width / 2}px, ${r.top + r.height / 2 - s.top - s.height / 2}px) scale(${k})`;
  };
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const ms = useStore.getState().effects ? MS : 0;
    stage.current!.animate([{ transform: zoomFrom(id), opacity: 0.4 }, { transform: "none", opacity: 1 }], { duration: ms, easing: EASE });
    root.current!.animate([{ backgroundColor: "transparent" }, {}], { duration: ms });
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const closing = useRef(false);
  const close = useCallback(() => {
    if (closing.current) return;
    closing.current = true;
    const ms = useStore.getState().effects ? MS : 0;
    const photo = useStore.getState().editId!;
    root.current!.classList.add("closing");
    stage.current!.animate([{}, { transform: zoomFrom(photo), opacity: 0 }], { duration: ms, easing: EASE, fill: "forwards" }).onfinish = () => {
      useStore.getState().closeEditor();
      useStore.getState().clearSelection();
    };
  }, []);

  useEffect(() => {
    if (!playing) return;
    if (next == null) return setPlaying(false);
    const t = window.setTimeout(() => go(next), 3500);
    return () => clearTimeout(t);
  }, [playing, next, go]);

  // ----- fingers -----
  const nav = useRef({ prev, next, close });
  nav.current = { prev, next, close };
  useEffect(() => {
    const el = stage.current!;
    type P = { x: number; y: number };
    let mode: "" | "wait" | "pan" | "swipe" | "pull" | "pinch" = "";
    let start: P = { x: 0, y: 0 };
    let base = { k: 1, x: 0, y: 0 };
    let gap = 0;
    let when = 0;
    let lastTap = 0;
    let tapTimer = 0;
    let moved: P = { x: 0, y: 0 };
    const mid = (t: TouchList): P => (t.length > 1 ? { x: (t[0].clientX + t[1].clientX) / 2, y: (t[0].clientY + t[1].clientY) / 2 } : { x: t[0].clientX, y: t[0].clientY });
    const spread = (t: TouchList) => Math.hypot(t[0].clientX - t[1].clientX, t[0].clientY - t[1].clientY);
    const centre = (): P => {
      const r = el.getBoundingClientRect();
      return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
    };
    /** Keeps a zoomed picture from being pushed off the screen. */
    const hold = (v: typeof base) => {
      const mx = (el.clientWidth * (v.k - 1)) / 2;
      const my = (el.clientHeight * (v.k - 1)) / 2;
      return { k: v.k, x: Math.max(-mx, Math.min(mx, v.x)), y: Math.max(-my, Math.min(my, v.y)) };
    };
    const slide = (x: number, anim: boolean, y = 0) => {
      const t = track.current!;
      t.style.transition = anim ? `transform ${MS}ms ${EASE}` : "none";
      t.style.transform = `translate3d(${x}px, ${y}px, 0)`;
    };
    const down = (e: TouchEvent) => {
      if ((e.target as HTMLElement).closest("video, audio")) return;
      setPlaying(false);
      start = mid(e.touches);
      base = { ...view.current };
      moved = { x: 0, y: 0 };
      when = e.timeStamp;
      if (e.touches.length === 2) {
        mode = "pinch";
        gap = spread(e.touches);
      } else mode = base.k > 1.01 ? "pan" : "wait";
    };
    const move = (e: TouchEvent) => {
      if (!mode) return;
      e.preventDefault();
      const p = mid(e.touches);
      moved = { x: p.x - start.x, y: p.y - start.y };
      if (mode === "pinch" && e.touches.length === 2) {
        const c = centre();
        const k = Math.max(0.7, Math.min(MAX_ZOOM, (base.k * spread(e.touches)) / gap));
        const f = k / base.k;
        view.current = { k, x: p.x - c.x - (start.x - c.x - base.x) * f, y: p.y - c.y - (start.y - c.y - base.y) * f };
        apply();
      } else if (mode === "pan") {
        view.current = hold({ k: base.k, x: base.x + moved.x, y: base.y + moved.y });
        apply();
      } else if (mode === "wait" && Math.hypot(moved.x, moved.y) > 8) {
        mode = Math.abs(moved.x) > Math.abs(moved.y) ? "swipe" : "pull";
      }
      if (mode === "swipe") {
        const edge = (moved.x > 0 && nav.current.prev == null) || (moved.x < 0 && nav.current.next == null);
        slide(edge ? moved.x / 3 : moved.x, false);
      } else if (mode === "pull") slide(0, false, Math.max(0, moved.y));
    };
    const up = (e: TouchEvent) => {
      const was = mode;
      if (was === "pinch" && e.touches.length === 1) {
        // One finger lifted: carry on moving the zoomed picture.
        start = mid(e.touches);
        base = { ...view.current };
        mode = "pan";
        return;
      }
      if (e.touches.length) return;
      mode = "";
      const quick = e.timeStamp - when < 260;
      if (was === "pinch" || was === "pan") {
        view.current = view.current.k < 1.05 ? { k: 1, x: 0, y: 0 } : hold(view.current);
        apply(true);
        setZoomed(view.current.k > 1.05);
      }
      if (was === "swipe") {
        const far = Math.abs(moved.x) > el.clientWidth * 0.35 || (quick && Math.abs(moved.x) > 30);
        const to = moved.x > 0 ? nav.current.prev : nav.current.next;
        if (far && to != null) {
          slide(Math.sign(moved.x) * (el.clientWidth + GAP), true);
          window.setTimeout(() => useStore.getState().setEditId(to), MS);
        } else slide(0, true);
      } else if (was === "pull") {
        if (moved.y > 110 || (quick && moved.y > 50)) nav.current.close();
        else slide(0, true);
      } else if (quick && Math.hypot(moved.x, moved.y) < 8) {
        if (e.timeStamp - lastTap < 300) {
          clearTimeout(tapTimer);
          lastTap = 0;
          const c = centre();
          const k = 2.5;
          view.current = view.current.k > 1.05 ? { k: 1, x: 0, y: 0 } : hold({ k, x: (c.x - start.x) * (k - 1), y: (c.y - start.y) * (k - 1) });
          apply(true);
          setZoomed(view.current.k > 1.05);
        } else {
          lastTap = e.timeStamp;
          tapTimer = window.setTimeout(() => setBare((b) => !b), 300);
        }
      }
    };
    el.addEventListener("touchstart", down, { passive: true });
    el.addEventListener("touchmove", move, { passive: false });
    el.addEventListener("touchend", up);
    el.addEventListener("touchcancel", up);
    return () => {
      clearTimeout(tapTimer);
      el.removeEventListener("touchstart", down);
      el.removeEventListener("touchmove", move);
      el.removeEventListener("touchend", up);
      el.removeEventListener("touchcancel", up);
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div className={`m-viewer${bare ? " bare" : ""}`} ref={root}>
      <div className="m-stage" ref={stage}>
        <div className="m-track" ref={track}>
          {[prev, id, next].map((p, i) =>
            p == null ? null : (
              <div key={p} className="m-slot" style={{ transform: `translateX(calc(${(i - 1) * 100}% + ${(i - 1) * GAP}px))` }}>
                <div className="m-zoom" {...(p === id ? { "data-current": true } : {})}>
                  <Picture id={p} active={p === id} zoomed={p === id && zoomed} />
                </div>
              </div>
            ),
          )}
        </div>
      </div>
      <div className="m-vtop">
        <button className="m-icon" onClick={close} aria-label="Back to the library">
          <BackIcon size={24} />
        </button>
        <Title id={id} />
        <button className={`m-icon${info ? " on" : ""}`} onClick={() => setInfo(!info)} aria-label="Properties">
          <InfoIcon size={22} />
        </button>
      </div>
      <div className="m-vbottom">
        {info && <Info id={id} />}
        <Strip seq={seq} at={at} onPick={go} />
        <div className="m-vacts">
          <button className="m-act" onClick={() => useStore.getState().toggleStar([id])}>
            <StarIcon size={22} filled={starred} />
            Star
          </button>
          <button className="m-act" onClick={() => rotatePictures([id], 90)}>
            <RotateIcon size={22} dir="right" />
            Rotate
          </button>
          <button className="m-act" onClick={() => (setBare(!playing), setPlaying(!playing))}>
            <PlayIcon size={22} />
            Slideshow
          </button>
          <button className="m-act" onClick={() => useStore.getState().setAlbumPicker([id])}>
            <InfoAlbum />
            Album
          </button>
        </div>
      </div>
    </div>
  );
}

const InfoAlbum = () => <span className="m-plus">+</span>;

/** The thumbnail at once, then the picture over it; the original's detail when zoomed. */
function Picture({ id, active, zoomed }: { id: number; active: boolean; zoomed: boolean }) {
  const video = useStore((s) => s.videos.has(id) || s.audio.has(id));
  const edits = useStore((s) => s.edits.get(id));
  const [full, setFull] = useState(false);
  const [sharp, setSharp] = useState(false);
  const [wantSharp, setWantSharp] = useState(false);
  const [movie, setMovie] = useState<string | null>(null);
  const [problem, setProblem] = useState("");
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  useLayoutEffect(() => {
    const el = box.current!;
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  useEffect(() => {
    if (zoomed) setWantSharp(true);
  }, [zoomed]);
  useEffect(() => {
    if (!video || !active) return setMovie(null);
    let live = true;
    sources
      .mediaUrl(id)
      .then((u) => live && setMovie(u ?? photoUrl(id)))
      .catch((e) => live && setProblem(String(e)));
    return () => {
      live = false;
    };
  }, [id, video, active]);

  const r = render(edits ?? []);
  const turned = Math.abs(r.rotate) % 180 === 90;
  // A picture turned on its side is laid out in the turned space, so it still fills the screen.
  const style: CSSProperties = {
    filter: r.filter || undefined,
    ...(turned && size ? { width: size.h, height: size.w, left: (size.w - size.h) / 2, top: (size.h - size.w) / 2 } : {}),
    transform: r.rotate ? `rotate(${r.rotate}deg)` : undefined,
  };
  return (
    <div className="m-pic" ref={box}>
      {!movie && <img src={thumbUrl(id)} style={style} alt="" draggable={false} />}
      {!video && <img src={photoUrl(id)} style={style} className={full ? "" : "loading"} onLoad={() => setFull(true)} decoding="async" alt="" draggable={false} />}
      {!video && wantSharp && <img src={`${photoUrl(id)}&zoom=1`} style={style} className={sharp ? "" : "loading"} onLoad={() => setSharp(true)} decoding="async" alt="" draggable={false} />}
      {movie && <video src={movie} controls playsInline autoPlay onError={() => setProblem("This movie can’t be played.")} />}
      {problem && active && <p className="m-problem">{problem}</p>}
    </div>
  );
}

function usePhoto(id: number) {
  const [photo, setPhoto] = useState<Photo | null>(null);
  useEffect(() => {
    let live = true;
    api
      .getPhoto(id)
      .then((p) => live && setPhoto(p))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [id]);
  return photo;
}

function Title({ id }: { id: number }) {
  const p = usePhoto(id);
  return (
    <div className="m-title">
      <b>{p?.folderName ?? ""}</b>
      <span>{p ? fmtDateTime(p.taken ?? p.mtime) : ""}</span>
    </div>
  );
}

function Info({ id }: { id: number }) {
  const p = usePhoto(id);
  const [name, setName] = useState<string | null>(null);
  useEffect(() => {
    setName(null);
    sources.originalName(id).then(setName).catch(() => {});
  }, [id]);
  if (!p) return null;
  const rows: [string, string][] = [
    ["Name", name ?? p.name],
    ["Folder", p.folderName],
    ["Date", fmtDateTime(p.taken ?? p.mtime)],
  ];
  if (p.width) rows.push(["Size", `${p.width} × ${p.height} pixels`]);
  if (p.size) rows.push(["File size", fmtBytes(p.size)]);
  return (
    <dl className="m-info">
      {rows.map(([k, v]) => (
        <div key={k}>
          <dt>{k}</dt>
          <dd>{v}</dd>
        </div>
      ))}
    </dl>
  );
}

/** The desktop editor's filmstrip. */
function Strip({ seq, at, onPick }: { seq: number[]; at: number; onPick: (id: number) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const v = useVirtualizer({ horizontal: true, count: seq.length, getScrollElement: () => ref.current, estimateSize: () => STRIP, overscan: 6 });
  useEffect(() => {
    if (at >= 0) v.scrollToIndex(at, { align: "center" });
  }, [at]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div className="m-strip" ref={ref}>
      <div style={{ width: v.getTotalSize(), height: STRIP, position: "relative" }}>
        {v.getVirtualItems().map((it) => (
          <img
            key={it.key}
            src={thumbUrl(seq[it.index])}
            className={it.index === at ? "on" : ""}
            style={{ transform: `translateX(${it.start}px)` }}
            onClick={() => onPick(seq[it.index])}
            decoding="async"
            draggable={false}
            alt=""
          />
        ))}
      </div>
    </div>
  );
}
