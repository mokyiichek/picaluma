// Lightroom / Camera Raw develop settings read from XMP (src-tauri/src/xmp.rs), drawn on the
// pixels: white balance, exposure, the tone sliders, parametric and point curves (one lookup
// table per channel), then vibrance and saturation. An approximation of Adobe's rendering, close
// enough that the picture looks as it was edited.

import type { Edit } from "./effects";

const clamp01 = (x: number) => (x < 0 ? 0 : x > 1 ? 1 : x);

/** Monotone cubic through Lightroom's curve points (0–255 pairs, flattened). */
function pointCurve(flat: number[] | undefined): ((x: number) => number) | null {
  if (!flat || flat.length < 4) return null;
  const xs: number[] = [];
  const ys: number[] = [];
  for (let i = 0; i + 1 < flat.length; i += 2) {
    if (xs.length && flat[i] <= xs[xs.length - 1]) continue;
    xs.push(flat[i] / 255);
    ys.push(flat[i + 1] / 255);
  }
  const n = xs.length;
  if (n < 2) return null;
  const d: number[] = [];
  for (let i = 0; i < n - 1; i++) d.push((ys[i + 1] - ys[i]) / (xs[i + 1] - xs[i]));
  const m: number[] = [d[0]];
  for (let i = 1; i < n - 1; i++) m.push(d[i - 1] * d[i] <= 0 ? 0 : (d[i - 1] + d[i]) / 2);
  m.push(d[n - 2]);
  for (let i = 0; i < n - 1; i++) {
    if (d[i] === 0) {
      m[i] = m[i + 1] = 0;
      continue;
    }
    const a = m[i] / d[i];
    const b = m[i + 1] / d[i];
    const s = a * a + b * b;
    if (s > 9) {
      const t = 3 / Math.sqrt(s);
      m[i] = t * a * d[i];
      m[i + 1] = t * b * d[i];
    }
  }
  return (x) => {
    if (x <= xs[0]) return ys[0];
    if (x >= xs[n - 1]) return ys[n - 1];
    let i = 0;
    while (x > xs[i + 1]) i++;
    const h = xs[i + 1] - xs[i];
    const t = (x - xs[i]) / h;
    const t2 = t * t;
    const t3 = t2 * t;
    return (2 * t3 - 3 * t2 + 1) * ys[i] + (t3 - 2 * t2 + t) * h * m[i] + (-2 * t3 + 3 * t2) * ys[i + 1] + (t3 - t2) * h * m[i + 1];
  };
}

/** A soft bump around `c` (the parametric curve's regions). */
const bump = (g: number, c: number, w: number) => {
  const u = (g - c) / w;
  return u <= -1 || u >= 1 ? 0 : (1 - u * u) * (1 - u * u);
};

/** The tone part, per channel (for the lookup tables). */
export function lightroomCurve(e: Edit): (x: number, ch: number) => number {
  const p = e.lr ?? {};
  const n = (k: string) => p[k] ?? 0;
  // Strengths fitted against Lightroom's own exports of the same pictures.
  const ev = Math.pow(2, 0.9 * n("exposure"));
  const shoulder = Math.min(1, Math.max(0, n("exposure")));
  const t = n("temp") / 100;
  const ti = n("tint") / 100;
  const gain = [(1 + 1.36 * t) * (1 + 0.05 * ti), 1 - 0.1 * ti, (1 - 1.63 * t) * (1 + 0.05 * ti)];
  const contrast = Math.max(-0.45, Math.min(0.45, 0.21 * (n("contrast") / 100 + 0.25 * n("clarity") / 100 + 0.12 * n("texture") / 100 + 0.35 * n("dehaze") / 100)));
  const hi = n("highlights") / 100;
  const sh = n("shadows") / 100;
  const wh = n("whites") / 100;
  const bp = -0.015 * (n("blacks") / 100 - 0.3 * n("dehaze") / 100);
  const s1 = (p.split1 ?? 25) / 100;
  const s2 = (p.split2 ?? 50) / 100;
  const s3 = (p.split3 ?? 75) / 100;
  const regions: [number, number, number][] = [
    [n("pShadows"), s1 / 2, Math.max(0.1, s1)],
    [n("pDarks"), (s1 + s2) / 2, Math.max(0.1, s2 - s1 + 0.1)],
    [n("pLights"), (s2 + s3) / 2, Math.max(0.1, s3 - s2 + 0.1)],
    [n("pHighlights"), (s3 + 1) / 2, Math.max(0.1, 1 - s3)],
  ];
  const curves = (e.pts ?? []).map(pointCurve);
  const knee = 0.62;
  return (x, ch) => {
    // Exposure and white balance in linear light, with a soft shoulder so brightening rolls off.
    let l = Math.pow(x, 2.2) * gain[ch] * ev;
    if (l > knee && shoulder > 0) l += shoulder * (knee + (1 - knee) * (1 - Math.exp(-(l - knee) / (1 - knee))) - l);
    let g = Math.pow(clamp01(l), 1 / 2.2);
    // Whites and blacks move the end points.
    g = g / (1 - 0.1 * wh);
    g = clamp01((g - bp) / (1 - bp));
    // Highlights and shadows: smooth curves that leave black and white in place.
    g = g + hi * 0.04 * 6.75 * g * g * (1 - g);
    g = clamp01(g + sh * 0.35 * 6.75 * g * (1 - g) * (1 - g));
    // Contrast: an S-curve around the middle.
    g = clamp01(g + contrast * 2 * g * (1 - g) * (2 * g - 1));
    for (const [amt, c, w] of regions) if (amt) g = clamp01(g + 0.12 * (amt / 100) * bump(g, c, w));
    if (curves[0]) g = curves[0](g);
    const own = curves[ch + 1];
    if (own) g = own(g);
    return clamp01(g);
  };
}

/** Vibrance and saturation, on the pixels after the tone curve. */
export function lightroomColor(e: Edit, d: Uint8ClampedArray) {
  const p = e.lr ?? {};
  // Lightroom's colour profile is livelier than a camera's flat picture: a little saturation always.
  const sat = 0.1 + 1.08 * ((p.saturation ?? 0) / 100 + 0.1 * ((p.dehaze ?? 0) / 100));
  const vib = 1.16 * ((p.vibrance ?? 0) / 100);
  for (let i = 0; i < d.length; i += 4) {
    const r = d[i];
    const g = d[i + 1];
    const b = d[i + 2];
    const mx = Math.max(r, g, b);
    const mn = Math.min(r, g, b);
    const y = 0.299 * r + 0.587 * g + 0.114 * b;
    // Vibrance lifts muted colours most and goes easy on skin (red over green over blue).
    const muted = 1 - (mx - mn) / 255;
    const skin = r > g && g > b ? 0.75 : 1;
    const k = 1 + sat + (vib > 0 ? vib * muted * skin : vib);
    d[i] = y + (r - y) * k;
    d[i + 1] = y + (g - y) * k;
    d[i + 2] = y + (b - y) * k;
  }
}

export const hasLightroomColor = (e: Edit) => !!e.lr;

/** CSS stand-in for the grid while the real rendering is made. */
export function lightroomCss(e: Edit): string {
  const p = e.lr ?? {};
  const n = (k: string) => p[k] ?? 0;
  const bright = Math.pow(2, n("exposure") * 0.55) * (1 + 0.1 * (n("shadows") / 100) + 0.05 * (n("whites") / 100));
  const contrast = 1 + 0.3 * (n("contrast") / 100) + 0.1 * (n("clarity") / 100) + 0.2 * (n("dehaze") / 100) - 0.08 * (n("shadows") / 100);
  const sat = 1 + n("saturation") / 100 + 0.5 * (n("vibrance") / 100);
  const warm = n("temp") > 0 ? ` sepia(${(0.25 * n("temp")) / 100})` : "";
  return `brightness(${bright.toFixed(3)}) contrast(${contrast.toFixed(3)}) saturate(${Math.max(0, sat).toFixed(3)})${warm}`;
}
