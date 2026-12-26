// Line icons for the phone, drawn for Picaluma (no third-party artwork). They take the text colour.
import { ReactNode } from "react";

type P = { size?: number; className?: string; filled?: boolean };
const line = (children: ReactNode, { size = 24, className, filled }: P) => (
  <svg width={size} height={size} viewBox="0 0 24 24" className={className} fill={filled ? "currentColor" : "none"} stroke="currentColor" strokeWidth={1.8} strokeLinecap="round" strokeLinejoin="round" aria-hidden>
    {children}
  </svg>
);

export const PhotosGlyph = (p: P) =>
  line(
    <>
      <rect x="3" y="4.5" width="18" height="15" rx="3.2" />
      {p.filled ? <path d="M5 17l4.6-5 3.4 3.6 2.4-2.3L19 17" fill="none" stroke="var(--m-bg)" /> : <path d="M3.5 17l5.6-5.6 4 4 2.6-2.4 4.8 4.4" />}
      <circle cx="15.8" cy="9" r="1.3" fill={p.filled ? "var(--m-bg)" : "currentColor"} stroke="none" />
    </>,
    p,
  );
export const FoldersGlyph = (p: P) => line(<path d="M3 7.6A2.6 2.6 0 0 1 5.6 5h3.1c.7 0 1.3.3 1.8.8l1 1.1c.3.4.8.6 1.3.6h5.6A2.6 2.6 0 0 1 21 10.100v6.300A2.600 2.600 0 0 1 18.400 19H5.600A2.600 2.600 0 0 1 3 16.400z" />, p);
export const AlbumsGlyph = (p: P) =>
  line(
    <>
      <rect x="3.500" y="9" width="17" height="11" rx="2.600" />
      <path d="M5.800 6h12.400M8 3.200h8" fill="none" />
    </>,
    p,
  );
export const SearchGlyph = (p: P) =>
  line(
    <>
      <circle cx="10.800" cy="10.800" r="6.300" fill="none" strokeWidth={p.filled ? 2.600 : 1.800} />
      <path d="M15.600 15.600 20.300 20.300" strokeWidth={p.filled ? 2.800 : 1.800} />
    </>,
    p,
  );
export const SortGlyph = (p: P) => line(<path d="M4 7h11M4 12h8M4 17h5M18 6.500v11M18 17.500l-2.800-2.800M18 17.500l2.800-2.800" />, p);
export const BackGlyph = (p: P) => line(<path d="M14.800 5 8 12l6.800 7" strokeWidth={2.200} />, p);
export const CloseGlyph = (p: P) => line(<path d="M6.500 6.500l11 11M17.500 6.500l-11 11" />, p);
export const CloudGlyph = (p: P) => line(<path d="M7.200 18.500a4.200 4.200 0 0 1-.6-8.350 5.600 5.600 0 0 1 10.800-.65 4.550 4.550 0 0 1-.4 9z" />, p);
export const StarGlyph = (p: P) => line(<path d="m12 3.600 2.550 5.300 5.800.8-4.200 4.050 1 5.750L12 16.750 6.850 19.500l1-5.750L3.650 9.700l5.800-.8z" />, p);
export const PinGlyph = (p: P) =>
  line(
    <>
      <path d="M12 21c4-4.300 6.500-7.600 6.500-11a6.500 6.500 0 0 0-13 0c0 3.400 2.500 6.700 6.500 11z" />
      <circle cx="12" cy="10" r="2.300" />
    </>,
    p,
  );
export const MovieGlyph = (p: P) =>
  line(
    <>
      <rect x="3" y="6" width="12.500" height="12" rx="2.800" />
      <path d="m15.500 11 5.500-3v8l-5.500-3z" />
    </>,
    p,
  );
export const PlayGlyph = (p: P) => line(<path d="M8 5.300v13.400L19 12z" fill="currentColor" />, p);
export const RotateGlyph = (p: P) => line(<path d="M19.500 12a7.500 7.500 0 1 1-2.700-5.760M17.600 2.800v3.800h-3.800" />, p);
export const AddGlyph = (p: P) =>
  line(
    <>
      <rect x="3.500" y="3.500" width="17" height="17" rx="4" />
      <path d="M12 8.200v7.600M8.200 12h7.600" />
    </>,
    p,
  );
export const InfoGlyph = (p: P) =>
  line(
    <>
      <circle cx="12" cy="12" r="8.500" />
      <path d="M12 11.200v5M12 7.800v.1" strokeWidth={2.100} />
    </>,
    p,
  );
export const TickGlyph = (p: P) => line(<path d="m5.500 12.500 4.300 4.300 8.700-9.300" strokeWidth={3} />, p);
export const MoreGlyph = (p: P) => line(<path d="M5.500 12h.01M12 12h.01M18.500 12h.01" strokeWidth={3} />, p);
