import { api } from "./api";
import { askPassword, confirmAsk, notify } from "./dialogs";
import { useStore } from "./store";
import { pushUndo } from "./undo";

/**
 * Picasa's Hidden Folders: Folder › Hide Folder moves a folder out of the folder list into the
 * Hidden Folders group at its bottom (closed by default). With a password, opening the group asks
 * for it every time; closing it hides the folders again.
 */
export async function toggleHiddenFolders(open = !useStore.getState().hiddenOpen) {
  const s = useStore.getState();
  if (!open) return leaveHidden();
  if (s.snapshot?.hiddenPassword) {
    const pw = await askPassword("Password for Hidden Folders:");
    if (pw == null) return;
    if (!(await api.checkHiddenPassword(pw))) return notify("That password isn't right.", "warning");
  }
  useStore.getState().setHiddenOpen(true);
}

/** Closes Hidden Folders, moving off a hidden folder that was being looked at. */
function leaveHidden() {
  const s = useStore.getState();
  s.setHiddenOpen(false);
  const cur = s.currentFolderId != null ? s.folderById.get(s.currentFolderId) : undefined;
  const first = s.snapshot?.folders[0]?.id;
  if (cur?.hidden && first != null) s.selectFolder(first);
}

/** Folder › Hide Folder / Unhide Folder (undoable). Hiding offers a password while there's none, as Picasa did. */
export async function hideFolders(ids: number[], hide: boolean) {
  if (!ids.length) return;
  if (hide) {
    const one = ids.length === 1 ? useStore.getState().folderById.get(ids[0])?.name : undefined;
    const what = one ? `"${one}"` : `${ids.length} folders`;
    const ok = await confirmAsk(`Hide ${what}?\n\nIt moves to Hidden Folders at the bottom of the folder list, out of the library and search, until Hidden Folders is opened.`, {
      ok: "Hide Folder",
      dontAskKey: "hideFolder",
    });
    if (!ok) return;
  }
  try {
    await applyHide(ids, hide);
  } catch (e) {
    return notify(String(e), "error");
  }
  pushUndo({ label: hide ? "Hide Folder" : "Unhide Folder", undo: () => applyHide(ids, !hide), redo: () => applyHide(ids, hide) });
  if (hide && !useStore.getState().snapshot?.hiddenPassword) {
    const lock = await confirmAsk(
      "Protect Hidden Folders with a password?\n\nThen Hidden Folders asks for it every time it opens. You can add, change or remove it later by right-clicking Hidden Folders.",
      {
        ok: "Set Password...",
        cancel: "No Password",
      },
    );
    if (lock) await addHiddenPassword();
  }
}

async function applyHide(ids: number[], hide: boolean) {
  await api.hideFolders(ids, hide);
  await useStore.getState().loadSnapshot();
  const s = useStore.getState();
  if (hide && !s.hiddenOpen && s.currentFolderId != null && ids.includes(s.currentFolderId)) {
    const first = s.snapshot?.folders[0]?.id;
    if (first != null) s.selectFolder(first);
  }
  if (!hide && !s.snapshot?.hiddenFolders?.length) s.setHiddenOpen(false);
}

/** Asks for a new password twice. Null when cancelled or the two don't match. */
async function askNewPassword(): Promise<string | null> {
  const pw = await askPassword("New password for Hidden Folders:");
  if (!pw) return null;
  const again = await askPassword("Type the password again:");
  if (again == null) return null;
  if (again !== pw) {
    notify("The two passwords don't match. The password wasn't changed.", "warning");
    return null;
  }
  return pw;
}

async function store(old: string, next: string, done: string) {
  try {
    await api.setHiddenPassword(old, next);
  } catch (e) {
    return notify(String(e), "warning");
  }
  leaveHidden();
  await useStore.getState().loadSnapshot();
  notify(done);
}

/** Hidden Folders › Add a Password. */
export async function addHiddenPassword() {
  const pw = await askNewPassword();
  if (pw) await store("", pw, "Hidden Folders now asks for this password before it opens.");
}

/** Hidden Folders › Change Password. */
export async function changeHiddenPassword() {
  const old = await askPassword("Current password for Hidden Folders:");
  if (old == null) return;
  if (!(await api.checkHiddenPassword(old))) return notify("That password isn't right.", "warning");
  const pw = await askNewPassword();
  if (pw) await store(old, pw, "The Hidden Folders password was changed.");
}

/** Hidden Folders › Remove Password. */
export async function removeHiddenPassword() {
  const old = await askPassword("Current password for Hidden Folders:", "Remove Password");
  if (old != null) await store(old, "", "Hidden Folders no longer asks for a password.");
}
