import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useVirtualizer } from "@tanstack/react-virtual";
import { CSSProperties, ReactNode, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, officeUrl, Photo, Sheet, SlideShape, Slides } from "../api";
import { fmtBytes, GoPage, PagedStage, PT } from "./PdfView";

// Word, Excel and PowerPoint files in the Edit view, read and drawn by Picaluma itself (no Office
// needed): Word pages laid out by docx-preview, sheets and slides from what `office.rs` reads.
// One page, sheet or slide at a time, with the same zoom, keys and page bar as PDFs.

type Kind = 0 | 1 | 2;
const LABEL = ["Page", "Sheet", "Slide"] as const;
const FONT = 'Calibri, Carlito, "Segoe UI", Arial, sans-serif';

/** What the viewer shows of a file: pages measured in CSS pixels at actual size. */
export interface Doc {
  count: number;
  /** Page n's size at actual size, and the paper size fitted to the view. */
  size: (n: number) => [number, number];
  fitSize?: (n: number) => [number, number];
  actualFit?: boolean;
  /** Page n drawn at its actual size (the stage scales it). */
  page: (n: number) => ReactNode;
  /** Small picture of page n for the list on the left, at most `w` wide. */
  thumb?: (n: number, w: number) => ReactNode;
  names?: string[];
  note?: string;
}

export default function OfficeEditor({
  id,
  kind,
  photo,
  active,
  caption,
  onBack,
  given,
}: {
  id: number;
  kind: Kind;
  photo: Photo | null;
  active: boolean;
  caption: ReactNode;
  onBack: () => void;
  /** A document already read (the UI test page). */
  given?: Doc | "failed" | null;
}) {
  const read = useOfficeDoc(given === undefined ? id : null, kind);
  const doc = given === undefined ? read : given;
  const [page, setPageRaw] = useState({ id, n: 0, dir: 0 });
  const n = page.id === id ? page.n : 0;
  const count = doc && doc !== "failed" ? doc.count : 0;
  const goPage: GoPage = useCallback(
    (to) =>
      setPageRaw((p) => {
        const cur = p.id === id ? p.n : 0;
        const t = Math.max(0, Math.min(count - 1, typeof to === "function" ? to(cur) : to));
        return p.id === id && p.n === t ? p : { id, n: t, dir: Math.sign(t - cur) };
      }),
    [id, count],
  );
  const ok = doc && doc !== "failed" && count > 0 ? doc : null;
  return (
    <>
      <OfficePanel photo={photo} kind={kind} doc={ok} page={n} goPage={goPage} />
      <div className="edit-center">
        <PagedStage
          id={id}
          count={count}
          page={n}
          dir={page.id === id ? page.dir : 0}
          goPage={goPage}
          active={active}
          onBack={onBack}
          label={LABEL[kind]}
          size={ok ? ok.size(n) : null}
          fitSize={ok?.fitSize?.(n)}
          actualFit={ok?.actualFit}
          failed={
            doc === "failed" || (doc && !count)
              ? `This ${["document", "workbook", "presentation"][kind]} can't be shown inside Picaluma (it may be password-protected, damaged or an older Office format).`
              : null
          }
          render={(dw) => ok && <Scaled k={dw / ok.size(n)[0]}>{ok.page(n)}</Scaled>}
        />
        {caption}
      </div>
    </>
  );
}

/** Content laid out at actual size, shown scaled by `k`. */
function Scaled({ k, children, style }: { k: number; children: ReactNode; style?: CSSProperties }) {
  return (
    <div className="office-scaled" style={{ transform: `scale(${k})`, ...style }}>
      {children}
    </div>
  );
}

function useOfficeDoc(id: number | null, kind: Kind): Doc | "failed" | null {
  const [doc, setDoc] = useState<{ id: number; doc: Doc | "failed" } | null>(null);
  const word = useWordPages(kind === 0 ? id : null);
  useEffect(() => {
    if (kind === 0 || id == null) return;
    let live = true;
    const done = (d: Doc | "failed") => live && setDoc({ id, doc: d });
    if (kind === 1)
      api.officeSheets(id).then(
        (s) => done(sheetsDoc(s)),
        () => done("failed"),
      );
    else
      api.officeSlides(id).then(
        (s) => done(slidesDoc(id, s)),
        () => done("failed"),
      );
    return () => {
      live = false;
    };
  }, [id, kind]);
  if (kind === 0) return word;
  return doc && doc.id === id ? doc.doc : null;
}

// ---------- Panel ----------

function OfficePanel({ photo, kind, doc, page, goPage }: { photo: Photo | null; kind: Kind; doc: Doc | null; page: number; goPage: GoPage }) {
  const count = doc?.count ?? 0;
  const label = LABEL[kind].toLowerCase();
  return (
    <div className="edit-left">
      <div className="video-panel pdf-panel">
        <b className="lbl" title={photo?.name}>
          {photo?.name ?? ""}
        </b>
        {photo && (
          <span className="muted">
            {count ? `${count} ${label}${count === 1 ? "" : "s"} · ` : ""}
            {fmtBytes(photo.size)}
          </span>
        )}
        <button className="tbtn" disabled={!photo} onClick={() => photo && api.openInDefaultApp(photo.path)}>
          Open in Default App
        </button>
        <button className="tbtn" disabled={!photo} onClick={() => photo && revealItemInDir(photo.path)}>
          Locate on Disk
        </button>
        {doc?.note && <span className="muted office-note">{doc.note}</span>}
      </div>
      {doc?.names ? (
        <div className="pdf-thumbs office-names">
          {doc.names.map((name, i) => (
            <button key={i} className={`office-name${i === page ? " cur" : ""}`} onClick={() => goPage(i)} title={name}>
              {name}
            </button>
          ))}
        </div>
      ) : (
        doc?.thumb && <PageThumbs doc={doc} label={LABEL[kind]} page={page} goPage={goPage} />
      )}
    </div>
  );
}

const THUMB_W = 120;
const THUMB_H = 140;

function PageThumbs({ doc, label, page, goPage }: { doc: Doc; label: string; page: number; goPage: GoPage }) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const box = (n: number) => {
    const [w, h] = doc.fitSize?.(n) ?? doc.size(n);
    const k = Math.min(THUMB_W / w, THUMB_H / h);
    return { k, w: Math.round(w * k), h: Math.round(h * k) };
  };
  const v = useVirtualizer({
    count: doc.count,
    getScrollElement: () => scrollRef.current,
    estimateSize: (i) => box(i).h + 38,
    overscan: 3,
  });
  useEffect(() => {
    v.scrollToIndex(page, { align: "auto" });
  }, [page, doc]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div className="pdf-thumbs" ref={scrollRef}>
      <div style={{ height: v.getTotalSize(), position: "relative" }}>
        {v.getVirtualItems().map((it) => {
          const b = box(it.index);
          return (
            <button
              key={it.index}
              className={`pdf-thumb${it.index === page ? " cur" : ""}`}
              style={{ top: it.start, height: it.size }}
              onClick={() => goPage(it.index)}
              title={`${label} ${it.index + 1}`}
            >
              <div className="office-thumb" style={{ width: b.w, height: b.h }}>
                <Scaled k={b.k}>{doc.thumb!(it.index, THUMB_W)}</Scaled>
              </div>
              <span>{it.index + 1}</span>
            </button>
          );
        })}
      </div>
    </div>
  );
}

// ---------- Excel ----------

const HEAD_W = 40;
const ROW_H = 20;
const colName = (c: number) => {
  let s = "";
  for (c += 1; c > 0; c = Math.floor((c - 1) / 26)) s = String.fromCharCode(65 + ((c - 1) % 26)) + s;
  return s;
};

interface SheetLayout {
  sheet: Sheet;
  widths: number[];
  heights: number[];
  w: number;
  h: number;
}

function layoutSheet(sheet: Sheet): SheetLayout {
  let maxR = 0;
  let maxC = 0;
  for (const row of sheet.rows) {
    if (row.cells.length) maxR = Math.max(maxR, row.r);
    for (const c of row.cells) maxC = Math.max(maxC, c.c);
  }
  for (const m of sheet.merges) {
    maxR = Math.max(maxR, m[2]);
    maxC = Math.max(maxC, m[3]);
  }
  // A few empty rows and columns past the data, as a sheet looks.
  const cols = Math.max(maxC + 3, 6);
  const rows = Math.max(maxR + 4, 12);
  const widths = Array.from({ length: cols }, (_, i) => Math.round((sheet.cols[i] ?? 48) * PT));
  const heights = Array.from({ length: rows }, () => ROW_H);
  for (const row of sheet.rows) if (row.r < rows && row.h != null) heights[row.r] = Math.round(row.h * PT);
  return {
    sheet,
    widths,
    heights,
    w: HEAD_W + widths.reduce((a, b) => a + b, 0),
    h: ROW_H + heights.reduce((a, b) => a + b, 0),
  };
}

export function sheetsDoc(sheets: Sheet[]): Doc {
  const layouts = sheets.map(layoutSheet);
  return {
    count: sheets.length,
    size: (n) => [layouts[n].w, layouts[n].h],
    actualFit: true,
    page: (n) => <SheetTable layout={layouts[n]} />,
    names: sheets.map((s) => s.name),
    note: sheets.some((s) => s.truncated) ? "Big sheets show their first 1,000 rows and 60 columns." : undefined,
  };
}

function SheetTable({ layout }: { layout: SheetLayout }) {
  const { sheet, widths, heights } = layout;
  const grid = useMemo(() => {
    const cells = new Map<number, Map<number, Sheet["rows"][number]["cells"][number]>>();
    for (const row of sheet.rows) cells.set(row.r, new Map(row.cells.map((c) => [c.c, c])));
    const span = new Map<string, [number, number]>();
    const covered = new Set<string>();
    for (const [r0, c0, r1, c1] of sheet.merges) {
      span.set(`${r0}:${c0}`, [r1 - r0 + 1, c1 - c0 + 1]);
      for (let r = r0; r <= r1; r++) for (let c = c0; c <= c1; c++) if (r !== r0 || c !== c0) covered.add(`${r}:${c}`);
    }
    return { cells, span, covered };
  }, [sheet]);
  return (
    <table className="office-sheet" style={{ width: layout.w, fontFamily: FONT }}>
      <colgroup>
        <col style={{ width: HEAD_W }} />
        {widths.map((w, i) => (
          <col key={i} style={{ width: w }} />
        ))}
      </colgroup>
      <tbody>
        <tr style={{ height: ROW_H }}>
          <th className="corner" />
          {widths.map((_, i) => (
            <th key={i}>{colName(i)}</th>
          ))}
        </tr>
        {heights.map((h, r) => {
          const row = grid.cells.get(r);
          return (
            <tr key={r} style={{ height: h }}>
              <th>{r + 1}</th>
              {widths.map((_, c) => {
                const key = `${r}:${c}`;
                if (grid.covered.has(key)) return null;
                const cell = row?.get(c);
                const sp = grid.span.get(key);
                // Text runs on over empty cells to the right, as in Excel.
                const spill = !!cell && !cell.n && !sp && !row?.get(c + 1)?.v && !grid.covered.has(`${r}:${c + 1}`);
                return (
                  <td
                    key={c}
                    rowSpan={sp?.[0]}
                    colSpan={sp?.[1]}
                    className={`${cell?.n ? "num" : ""}${spill ? " spill" : ""}${sp ? " merged" : ""}`}
                    style={
                      cell && (cell.fill || cell.color || cell.b)
                        ? {
                            background: cell.fill,
                            color: cell.color,
                            fontWeight: cell.b ? 700 : undefined,
                          }
                        : undefined
                    }
                  >
                    {cell?.v}
                  </td>
                );
              })}
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

// ---------- PowerPoint ----------

export function slidesDoc(id: number, deck: Slides): Doc {
  const w = deck.w * PT;
  const h = deck.h * PT;
  return {
    count: deck.slides.length,
    size: () => [w, h],
    page: (n) => <SlideView id={id} deck={deck} n={n} />,
    thumb: (n) => <SlideView id={id} deck={deck} n={n} />,
  };
}

function SlideView({ id, deck, n }: { id: number; deck: Slides; n: number }) {
  const s = deck.slides[n];
  return (
    <div
      className="office-slide"
      style={{
        width: deck.w * PT,
        height: deck.h * PT,
        background: s.bg ?? "#fff",
        backgroundImage: s.bgImage ? `url("${officeUrl(id, { part: s.bgImage })}")` : undefined,
        fontFamily: FONT,
      }}
    >
      {s.shapes.map((sh, i) => (
        <ShapeView key={i} id={id} sh={sh} />
      ))}
    </div>
  );
}

const ANCHOR: Record<string, string> = {
  t: "flex-start",
  ctr: "center",
  b: "flex-end",
  just: "flex-start",
  dist: "center",
};
const ALIGN: Record<string, CSSProperties["textAlign"]> = {
  l: "left",
  ctr: "center",
  r: "right",
  just: "justify",
  dist: "justify",
};

function ShapeView({ id, sh }: { id: number; sh: SlideShape }) {
  const w = sh.w * PT;
  const h = sh.h * PT;
  const style: CSSProperties = {
    left: sh.x * PT,
    top: sh.y * PT,
    width: w,
    height: h,
    transform: sh.rot ? `rotate(${sh.rot}deg)` : undefined,
    background: sh.fill ?? undefined,
    border: sh.line ? `${PT}px solid ${sh.line}` : undefined,
    borderRadius: sh.geom === "ellipse" ? "50%" : sh.geom === "roundRect" ? Math.min(w, h) * 0.1667 : undefined,
    justifyContent: ANCHOR[sh.anchor] ?? "flex-start",
  };
  return (
    <div className="office-shape" style={style}>
      {sh.image && <img src={officeUrl(id, { part: sh.image })} alt="" draggable={false} onError={(e) => (e.currentTarget.style.visibility = "hidden")} />}
      {sh.table && (
        <table className="office-slide-table">
          <tbody>
            {sh.table.map((row, r) => (
              <tr key={r}>
                {row.map((c, i) => (
                  <td key={i}>{c}</td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {sh.paras.length > 0 && (
        <div className="office-text">
          {sh.paras.map((p, i) => {
            const first = p.runs[0];
            const size = Math.max(...p.runs.map((r) => r.size), 1) * PT;
            const indent = p.bullet ? (p.level + 1) * 0.375 * 96 : p.level * 0.375 * 96;
            return (
              <p
                key={i}
                style={{
                  textAlign: ALIGN[p.align] ?? "left",
                  fontSize: size,
                  paddingLeft: indent,
                  textIndent: p.bullet ? -0.3 * 96 : undefined,
                }}
              >
                {p.bullet && p.runs.some((r) => r.text.trim()) && (
                  <span
                    style={{
                      color: first?.color ?? undefined,
                      display: "inline-block",
                      width: 0.3 * 96,
                      textIndent: 0,
                    }}
                  >
                    •
                  </span>
                )}
                {p.runs.map((r, j) =>
                  r.text === "\n" ? (
                    <br key={j} />
                  ) : (
                    <span
                      key={j}
                      style={{
                        fontSize: r.size * PT,
                        fontWeight: r.bold ? 700 : undefined,
                        fontStyle: r.italic ? "italic" : undefined,
                        textDecoration: r.underline ? "underline" : undefined,
                        color: r.color ?? undefined,
                      }}
                    >
                      {r.text || " "}
                    </span>
                  ),
                )}
              </p>
            );
          })}
        </div>
      )}
    </div>
  );
}

// ---------- Word ----------

/**
 * A Word document laid out by docx-preview into pages (Word's own page breaks, as saved), kept
 * off screen; the viewer shows one page at a time by moving it into the stage.
 */
function useWordPages(id: number | null): Doc | "failed" | null {
  const [state, setState] = useState<{
    id: number;
    doc: Doc | "failed";
  } | null>(null);
  useEffect(() => {
    if (id == null) return;
    let live = true;
    const word = loadWord(officeUrl(id, { raw: true }));
    word.doc.then(
      (doc) => live && setState({ id, doc }),
      () => live && setState({ id, doc: "failed" }),
    );
    return () => {
      live = false;
      word.close();
    };
  }, [id]);
  return state && state.id === id ? state.doc : null;
}

/** Lays out the Word file at `url` off screen; `close` removes it. */
export function loadWord(url: string): {
  doc: Promise<Doc>;
  close: () => void;
} {
  {
    const host = document.createElement("div");
    host.className = "office-word-host";
    const styles = document.createElement("div");
    host.appendChild(styles);
    const body = document.createElement("div");
    host.appendChild(body);
    document.body.appendChild(host);
    const doc = (async (): Promise<Doc> => {
      const [{ renderAsync }, bytes] = await Promise.all([import("docx-preview"), fetch(url).then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(r.status)))]);
      await renderAsync(bytes, body, styles, {
        className: "docx",
        inWrapper: false,
        breakPages: true,
        ignoreLastRenderedPageBreak: false,
        renderHeaders: true,
        renderFooters: true,
        renderFootnotes: true,
        useBase64URL: true,
        experimental: true,
      });
      await document.fonts?.ready;
      const pages = [...body.querySelectorAll<HTMLElement>(":scope > section.docx")];
      if (!pages.length) throw new Error("no pages");
      const sizes = pages.map((p) => {
        const w = p.offsetWidth;
        const paper = parseLength(p.style.minHeight) || p.offsetHeight;
        return { w, paper, h: Math.max(paper, p.offsetHeight) };
      });
      return {
        count: pages.length,
        size: (n) => [sizes[n].w, sizes[n].h],
        fitSize: (n) => [sizes[n].w, sizes[n].paper],
        page: (n) => <WordPage el={pages[n]} />,
        thumb: (n) => <WordPage el={pages[n]} clone />,
      };
    })();
    return { doc, close: () => host.remove() };
  }
}

/** A CSS length in pt or px (docx-preview writes points) as CSS pixels. */
function parseLength(v: string): number {
  const x = parseFloat(v);
  if (!isFinite(x)) return 0;
  return v.endsWith("pt") ? x * PT : v.endsWith("in") ? x * 96 : v.endsWith("cm") ? (x * 96) / 2.54 : v.endsWith("mm") ? (x * 96) / 25.4 : x;
}

/** One laid-out Word page: the page itself (moved here, and back when done) or a copy. */
function WordPage({ el, clone }: { el: HTMLElement; clone?: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const box = ref.current;
    if (!box) return;
    if (clone) {
      box.appendChild(el.cloneNode(true));
      return () => box.replaceChildren();
    }
    const home = el.parentElement;
    const next = el.nextSibling;
    box.appendChild(el);
    return () => {
      if (home && el.parentElement === box) home.insertBefore(el, next && next.parentNode === home ? next : null);
    };
  }, [el, clone]);
  return <div ref={ref} className="office-word" />;
}
