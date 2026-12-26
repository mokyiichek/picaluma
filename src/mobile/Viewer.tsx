import { CSSProperties, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, Photo, photoUrl, thumbUrl } from "../api";
import { render } from "../effects";
import { fmtBytes, fmtDateTime } from "../format";
import { useStore } from "../store";
import { rotatePictures } from "./SelectBar";
import { sources } from "./sources";
import { grid, Seq, useNav } from "./nav";
import { AddGlyph, BackGlyph, InfoGlyph, PlayGlyph, RotateGlyph, StarGlyph } from "./icons";

const EASE = "cubic-bezier(0.2, 0.8, 0.2, 1)";
const MS = 230;
const MAX_ZOOM = 6;
/** Space between two pictures while swiping. */
const GAP = 20;

type P = { x: number; y: number };
const matrix = (el: HTMLElement) => new DOMMatrix(getComputedStyle(el).transform);

/** One picture, full screen: swipe for the next, pinch or double-tap to zoom, pull down to close. */
export default function Viewer({ start, seq }: { start: number; seq: Seq }) {
  /** The picture's place in the row it was opened from. */
  const [origin] = useState(() => Math.max(0, seq.find(start)));
  const [place, setPlace] = useState(origin);
  const id = seq.at(place) ?? start;
  const starred = useStore((s) => s.starred.has(id));
  const gone = useStore((s) => !s.folderOfPhoto.has(id));
  const [bare, setBare] = useState(false);
  const [info, setInfo] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [zoomed, setZoomed] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const back = useRef<HTMLDivElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const track = useRef<HTMLDivElement>(null);
  const view = useRef({ k: 1, x: 0, y: 0 });
  const now = useRef({ place, id });
  now.current = { place, id };

  const current = () => track.current?.querySelector<HTMLElement>("[data-current]") ?? null;
  const apply = (ms = 0) => {
    const el = current();
    if (!el) return;
    const { k, x, y } = view.current;
    el.style.transition = ms ? `transform ${ms}ms ${EASE}` : "none";
    el.style.transform = `translate3d(${x}px, ${y}px, 0) scale(${k})`;
  };
  /** Puts a place's picture (moved by `dx`) in the middle. */
  const slide = (to: number, dx: number, ms = 0) => {
    const t = track.current!;
    t.style.transition = ms ? `transform ${ms}ms ${EASE}` : "none";
    t.style.transform = `translate3d(${dx - (to - origin) * (stage.current!.clientWidth + GAP)}px, 0, 0)`;
  };
  // The next picture is current at once, while its slide is still running, so quick swipes
  // never wait for each other.
  const go = useCallback((to: number) => {
    if (to < 0 || to >= seq.length) return slide(now.current.place, 0, MS);
    setPlace(to);
    slide(to, 0, MS);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useLayoutEffect(() => {
    view.current = { k: 1, x: 0, y: 0 };
    setZoomed(false);
    for (const el of Array.from(track.current!.querySelectorAll<HTMLElement>(".m-zoom"))) el.style.transform = "";
  }, [place]);
  useEffect(() => {
    const turn = () => slide(now.current.place, 0);
    window.addEventListener("resize", turn);
    return () => window.removeEventListener("resize", turn);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  /** The size the picture has on screen. */
  const fitted = () => {
    const s = stage.current!;
    const img = current()?.querySelector("img");
    let shape = img?.naturalWidth ? img.naturalWidth / img.naturalHeight : 1;
    if (img?.dataset.turned) shape = 1 / shape;
    const w = Math.min(s.clientWidth, s.clientHeight * shape);
    return { w, h: w / shape };
  };
  // Grows out of its square in the grid and shrinks back into it.
  const toCell = (photo: number) => {
    const r = document.querySelector(`.m-screen.on [data-cell="${photo}"]`)?.getBoundingClientRect();
    const s = stage.current!;
    if (!r) return "scale(0.85)";
    const f = fitted();
    const k = Math.max(r.width / f.w, r.height / f.h);
    return `translate(${r.left + r.width / 2 - s.clientWidth / 2}px, ${r.top + r.height / 2 - s.clientHeight / 2}px) scale(${k})`;
  };
  useLayoutEffect(() => {
    const ms = useStore.getState().effects ? MS : 0;
    stage.current!.animate([{ transform: toCell(id), opacity: 0.6 }, { opacity: 1, offset: 0.3 }, { transform: "none", opacity: 1 }], { duration: ms, easing: EASE });
    back.current!.animate([{ opacity: 0 }, { opacity: 1 }], { duration: ms });
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const closing = useRef(false);
  const close = useCallback(() => {
    if (closing.current) return;
    closing.current = true;
    const ms = useStore.getState().effects ? MS : 0;
    const photo = now.current.id;
    grid.current?.reveal(photo);
    root.current!.classList.add("closing");
    if (view.current.k > 1) {
      view.current = { k: 1, x: 0, y: 0 };
      apply(ms);
    }
    const from = getComputedStyle(stage.current!).transform;
    const to = toCell(photo);
    back.current!.animate([{ opacity: getComputedStyle(back.current!).opacity }, { opacity: 0 }], { duration: ms, easing: "ease-out", fill: "forwards" });
    stage.current!.animate([{ transform: from, opacity: 1 }, { opacity: 1, offset: 0.55 }, { transform: to, opacity: 0 }], { duration: ms, easing: EASE, fill: "forwards" }).onfinish = () => useNav.setState({ viewing: null });
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (gone) useNav.setState({ viewing: null });
  }, [gone]);

  useEffect(() => {
    if (!playing) return;
    if (place + 1 >= seq.length) return setPlaying(false);
    const t = window.setTimeout(() => go(place + 1), 3500);
    return () => clearTimeout(t);
  }, [playing, place, seq, go]);

  // ----- fingers -----
  useEffect(() => {
    const el = stage.current!;
    let mode: "" | "wait" | "pan" | "swipe" | "pull" | "pinch" = "";
    let start: P = { x: 0, y: 0 };
    let base = { k: 1, x: 0, y: 0 };
    /** How far the row was from its place when the finger came down (a slide still running). */
    let left = 0;
    let gap = 0;
    let when = 0;
    let lastTap = 0;
    let tapTimer = 0;
    let moved: P = { x: 0, y: 0 };
    /** The last tenth of a second, for the speed at letting go. */
    let trail: { t: number; x: number; y: number }[] = [];
    const mid = (t: TouchList): P => (t.length > 1 ? { x: (t[0].clientX + t[1].clientX) / 2, y: (t[0].clientY + t[1].clientY) / 2 } : { x: t[0].clientX, y: t[0].clientY });
    const spread = (t: TouchList) => Math.max(20, Math.hypot(t[0].clientX - t[1].clientX, t[0].clientY - t[1].clientY));
    const speed = (): P => {
      const a = trail[0];
      const b = trail[trail.length - 1];
      return a && b && b.t > a.t ? { x: (b.x - a.x) / (b.t - a.t), y: (b.y - a.y) / (b.t - a.t) } : { x: 0, y: 0 };
    };
    /** Keeps a zoomed picture's edges at the screen's. */
    const hold = (v: typeof base) => {
      const f = fitted();
      const mx = Math.max(0, (f.w * v.k - el.clientWidth) / 2);
      const my = Math.max(0, (f.h * v.k - el.clientHeight) / 2);
      return { k: v.k, x: Math.max(-mx, Math.min(mx, v.x)), y: Math.max(-my, Math.min(my, v.y)) };
    };
    const soft = (v: number, held: number) => held + (v - held) * 0.35;
    const down = (e: TouchEvent) => {
      if ((e.target as HTMLElement).closest("video, audio")) return;
      setPlaying(false);
      start = mid(e.touches);
      moved = { x: 0, y: 0 };
      when = e.timeStamp;
      trail = [];
      const zoom = current();
      if (zoom && view.current.k > 1.01) {
        // Catch a picture that is still gliding.
        const m = matrix(zoom);
        view.current = { k: m.a, x: m.e, y: m.f };
        apply();
      }
      base = { ...view.current };
      left = matrix(track.current!).e + (now.current.place - origin) * (el.clientWidth + GAP);
      if (Math.abs(left) > 1) slide(now.current.place, left);
      if (e.touches.length === 2) {
        mode = "pinch";
        gap = spread(e.touches);
      } else mode = base.k > 1.01 ? "pan" : Math.abs(left) > 1 ? "swipe" : "wait";
    };
    const move = (e: TouchEvent) => {
      if (!mode) return;
      if (e.cancelable) e.preventDefault();
      const p = mid(e.touches);
      moved = { x: p.x - start.x, y: p.y - start.y };
      trail.push({ t: e.timeStamp, x: p.x, y: p.y });
      while (trail.length > 2 && e.timeStamp - trail[0].t > 100) trail.shift();
      if (mode === "pinch" && e.touches.length === 2) {
        let k = (base.k * spread(e.touches)) / gap;
        if (k > MAX_ZOOM) k = MAX_ZOOM * Math.pow(k / MAX_ZOOM, 0.3);
        if (k < 1) k = Math.pow(k, 0.5);
        const f = k / base.k;
        const cx = el.clientWidth / 2;
        const cy = el.clientHeight / 2;
        view.current = { k, x: p.x - cx - (start.x - cx - base.x) * f, y: p.y - cy - (start.y - cy - base.y) * f };
        apply();
      } else if (mode === "pan") {
        const v = { k: base.k, x: base.x + moved.x, y: base.y + moved.y };
        const h = hold(v);
        view.current = { k: v.k, x: soft(v.x, h.x), y: soft(v.y, h.y) };
        apply();
      } else if (mode === "wait" && Math.hypot(moved.x, moved.y) > 8) {
        mode = Math.abs(moved.x) > Math.abs(moved.y) ? "swipe" : "pull";
        // Starts from here, not with a jump of the distance it took to tell.
        start = p;
        moved = { x: 0, y: 0 };
      }
      if (mode === "swipe") {
        const dx = left + moved.x;
        const { place } = now.current;
        const edge = (dx > 0 && place === 0) || (dx < 0 && place + 1 >= seq.length);
        slide(place, edge ? dx / 3 : dx);
      } else if (mode === "pull") {
        const y = Math.max(0, moved.y);
        el.style.transform = `translate3d(${moved.x * 0.8}px, ${y}px, 0) scale(${Math.max(0.6, 1 - y / 900)})`;
        back.current!.style.opacity = String(Math.max(0.2, 1 - y / 420));
        root.current!.classList.toggle("pulled", y > 4);
      }
    };
    const up = (e: TouchEvent) => {
      const was = mode;
      if (was === "pinch" && e.touches.length === 1) {
        // One finger lifted: carry on moving the zoomed picture.
        start = mid(e.touches);
        base = { ...view.current };
        trail = [];
        mode = "pan";
        return;
      }
      if (e.touches.length) return;
      mode = "";
      const v = speed();
      if (was === "pinch" || was === "pan") {
        const k = Math.min(MAX_ZOOM, view.current.k);
        const f = k / view.current.k;
        const fling = was === "pan" ? 220 : 0;
        view.current = k < 1.05 ? { k: 1, x: 0, y: 0 } : hold({ k, x: view.current.x * f + v.x * fling, y: view.current.y * f + v.y * fling });
        apply(was === "pan" && Math.hypot(v.x, v.y) > 0.3 ? 520 : MS);
        setZoomed(view.current.k > 1.05);
      }
      if (was === "swipe") {
        const dx = left + moved.x;
        // The finger's own way decides: the row may still be sliding in from the swipe before.
        const way = Math.sign(moved.x);
        const flick = Math.abs(v.x) > 0.25 && Math.sign(v.x) === way;
        const far = dx * way > el.clientWidth * 0.4 && Math.abs(v.x) < 0.25;
        go(now.current.place - (flick || far ? way : 0));
      } else if (was === "pull") {
        if (moved.y > 110 || (v.y > 0.5 && moved.y > 24)) return close();
        root.current!.classList.remove("pulled");
        el.animate([{ transform: el.style.transform }, { transform: "none" }], { duration: MS, easing: EASE });
        back.current!.animate([{ opacity: back.current!.style.opacity || 1 }, { opacity: 1 }], { duration: MS });
        el.style.transform = "";
        back.current!.style.opacity = "";
      }
      if (e.timeStamp - when < 260 && Math.hypot(moved.x, moved.y) < 8 && was !== "pinch" && was !== "swipe" && was !== "pull") {
        if (e.timeStamp - lastTap < 300) {
          clearTimeout(tapTimer);
          lastTap = 0;
          const k = 2.5;
          view.current = view.current.k > 1.05 ? { k: 1, x: 0, y: 0 } : hold({ k, x: (el.clientWidth / 2 - start.x) * (k - 1), y: (el.clientHeight / 2 - start.y) * (k - 1) });
          apply(MS);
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
      <div className="m-back" ref={back} />
      <div className="m-stage" ref={stage}>
        <div className="m-track" ref={track}>
          {[place - 1, place, place + 1].map((o) => {
            const p = seq.at(o);
            return p == null ? null : (
              <div key={o} className="m-slot" style={{ transform: `translateX(calc(${(o - origin) * 100}% + ${(o - origin) * GAP}px))` }}>
                <div className="m-zoom" {...(o === place ? { "data-current": true } : {})}>
                  <Picture id={p} active={o === place} zoomed={o === place && zoomed} />
                </div>
              </div>
            );
          })}
        </div>
      </div>
      <div className="m-vtop">
        <button className="m-round" onClick={close} aria-label="Back to the Library">
          <BackGlyph size={24} />
        </button>
        <Title id={id} />
        <button className="m-round" onClick={() => setInfo(true)} aria-label="Properties">
          <InfoGlyph size={23} />
        </button>
      </div>
      <nav className="m-tabs m-vbottom">
        <button className={starred ? "m-gold" : ""} onClick={() => useStore.getState().toggleStar([id])}>
          <StarGlyph size={26} filled={starred} />
          Star
        </button>
        <button onClick={() => rotatePictures([id], 90)}>
          <RotateGlyph size={26} />
          Rotate
        </button>
        <button onClick={() => (setBare(!playing), setPlaying(!playing))}>
          <PlayGlyph size={26} />
          Slideshow
        </button>
        <button onClick={() => useStore.getState().setAlbumPicker([id])}>
          <AddGlyph size={26} />
          Album
        </button>
      </nav>
      {info && (
        <div className="m-sheetwrap" onClick={() => setInfo(false)}>
          <div className="m-sheet">
            <i className="m-grip" />
            <Info id={id} />
          </div>
        </div>
      )}
    </div>
  );
}

/** The thumbnail at once, then the picture over it; the original's detail when zoomed. */
function Picture({ id, active, zoomed }: { id: number; active: boolean; zoomed: boolean }) {
  const video = useStore((s) => s.videos.has(id) || s.audio.has(id));
  const edits = useStore((s) => s.edits.get(id));
  const [full, setFull] = useState(false);
  // Swiping past a picture shouldn't make the phone read it: it is asked for once it stays.
  const [asked, setAsked] = useState(false);
  useEffect(() => {
    const t = window.setTimeout(() => setAsked(true), active ? 70 : 320);
    return () => clearTimeout(t);
  }, [active]);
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
      {!movie && <img src={thumbUrl(id)} style={style} data-turned={turned || undefined} alt="" draggable={false} />}
      {!video && asked && <img src={photoUrl(id)} style={style} className={full ? "" : "loading"} onLoad={() => setFull(true)} decoding="async" alt="" draggable={false} />}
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

// Times are the camera's own, kept as if they were UTC.
const day = new Intl.DateTimeFormat("en-US", { month: "long", day: "numeric", year: "numeric", timeZone: "UTC" });
const time = new Intl.DateTimeFormat("en-US", { hour: "numeric", minute: "2-digit", timeZone: "UTC" });

function Title({ id }: { id: number }) {
  const p = usePhoto(id);
  return (
    <div className="m-title">
      <b>{p ? day.format(new Date((p.taken ?? p.mtime) * 1000)) : ""}</b>
      <span>{p ? time.format(new Date((p.taken ?? p.mtime) * 1000)) : ""}</span>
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
  if (p.width) rows.push(["Dimensions", `${p.width} × ${p.height} pixels`]);
  if (p.size) rows.push(["File Size", fmtBytes(p.size)]);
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
