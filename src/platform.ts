// Platform conventions: Ctrl on Windows becomes ⌘ on macOS, and menus show Mac key symbols.

export const isMac = navigator.userAgent.includes("Mac");

/** iPhone, iPad or Android: the phone layout (src/mobile). An iPad calls itself a Mac, but has a touch screen. */
export const isPhone = /iPhone|iPad|Android/.test(navigator.userAgent) || (isMac && navigator.maxTouchPoints > 1);

/** The "command" modifier: ⌘ on macOS, Ctrl elsewhere. */
export const mod = (e: { ctrlKey: boolean; metaKey: boolean }) => (isMac ? e.metaKey : e.ctrlKey);

/** Delete key: Delete on Windows; Delete (⌫, reported as Backspace) or Forward Delete on Mac. */
export const isDeleteKey = (e: KeyboardEvent) => e.key === "Delete" || (isMac && e.key === "Backspace");

/**
 * Permanent delete (skip the Recycle Bin / Trash): Shift+Del or Ctrl+Del on Windows, as in
 * Picasa and Explorer. On Mac ⌥⌘⌫ as in Finder, and also ⌥⌫ or ⇧⌫; plain ⌫ and ⌘⌫ use the Trash.
 */
export const isPermanentDelete = (e: KeyboardEvent) => (isMac ? e.altKey || e.shiftKey : e.shiftKey || e.ctrlKey);

export const binName = navigator.userAgent.includes("Windows") ? "Recycle Bin" : "Trash";

/** "Ctrl+Shift+S" → "⇧⌘S" on Mac; unchanged elsewhere. */
export function fmtShortcut(s: string): string {
  if (!isMac) return s;
  const parts = s.split("+");
  const key = parts.pop()!;
  const sym: Record<string, string> = { Ctrl: "⌘", Shift: "⇧", Alt: "⌥" };
  const order = ["Alt", "Shift", "Ctrl"];
  const mods = order
    .filter((m) => parts.includes(m))
    .map((m) => sym[m])
    .join("");
  const keyName: Record<string, string> = { Delete: "⌫", Backspace: "⌫", Enter: "↩", Left: "←", Right: "→", Esc: "⎋" };
  return mods + (keyName[key] ?? key);
}

/**
 * Picasa for Mac's own wording for commands that differ from Windows
 * (taken from Picasa 3.9 Mac's menu tables — see docs/PICASA_MAC_SPEC.md).
 */
const MAC_LABELS: Record<string, string> = {
  "Locate on Disk": "Show in Finder",
  Properties: "Get Info",
  "Options...": "Preferences...",
  Exit: "Close Window",
};
const MAC_SHORTCUTS: Record<string, string> = {
  "Close Window": "Ctrl+W",
  "Get Info": "Ctrl+I",
  "Preferences...": "Ctrl+,",
};

/** Menu label/shortcut as Picasa showed it on this platform. */
export function platformItem(label: string, shortcut?: string): { label: string; shortcut?: string } {
  if (!isMac) return { label, shortcut };
  const l = MAC_LABELS[label] ?? label;
  return { label: l, shortcut: MAC_SHORTCUTS[l] ?? shortcut };
}
/** When the last right-click / two-finger click / Control-click happened. */
let lastContextMenu = 0;
if (typeof window !== "undefined") window.addEventListener("contextmenu", () => (lastContextMenu = performance.now()), true);

/**
 * A real double-click with the main button. On a Mac a two-finger click right after another
 * click arrives as a double-click too, which opened Folder Properties (rename) by surprise.
 */
export function isPlainDoubleClick(e: { button: number; ctrlKey: boolean }): boolean {
  return e.button === 0 && !e.ctrlKey && performance.now() - lastContextMenu > 800;
}
