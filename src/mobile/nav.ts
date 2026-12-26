import { create } from "zustand";
import { albumAsFolder, sortFolders, State, useStore, VisibleFolder } from "../store";

export type Tab = "photos" | "folders" | "albums" | "search";
/** What a grid shows. */
export type Source = { kind: "all" } | { kind: "folder" | "album"; id: number } | { kind: "starred" | "movies" | "places" | "search" };

interface Nav {
  tab: Tab;
  /** A folder or album opened over the tabs. */
  page: Source | null;
  drives: boolean;
  /** Tapping pictures selects them. */
  selecting: boolean;
  viewing: { id: number; seq: Seq } | null;
  /** The sort sheet: for the folders, for the pictures of one folder or album, or both. */
  sort: { folders: boolean; here: number | null } | null;
  /** Search › what to look through. */
  only: { starred: boolean; movies: boolean; places: boolean };
}

export const useNav = create<Nav>(() => ({
  tab: "photos",
  page: null,
  drives: false,
  selecting: false,
  viewing: null,
  sort: null,
  only: { starred: false, movies: false, places: false },
}));

export function stopSelecting() {
  useNav.setState({ selecting: false });
  if (useStore.getState().selected.size) useStore.getState().clearSelection();
}

/** The grid on screen; the viewer asks it to show the picture it closes on. */
export const grid: { current: { reveal: (id: number) => void; toTop: () => void } | null } = { current: null };

const NONE: VisibleFolder[] = [];
const made = new Map<string, { key: unknown[]; value: VisibleFolder[] }>();

/** The folders and pictures of a source. The same list comes back until something in it changes. */
export function groupsOf(s: State, src: Source, only: Nav["only"]): VisibleFolder[] {
  const chosen = src.kind === "search" && (s.search || only.starred || only.movies || only.places);
  const stars = src.kind === "starred" || (chosen && only.starred);
  const movies = src.kind === "movies" || (chosen && only.movies);
  const places = src.kind === "places" || (chosen && only.places);
  const found = chosen ? s.search?.ids : undefined;
  const id = "id" in src ? src.id : 0;
  const name = `${src.kind} ${src.kind === "album" || src.kind === "folder" ? "one" : ""}`;
  const key = [id, s.snapshot, s.folderSort, s.sortReverse, s.hidden, stars && s.starred, movies && s.videos, places && s.geotagged, found, chosen];
  const last = made.get(name);
  if (last && last.key.every((k, i) => k === key[i])) return last.value;
  let value = NONE;
  if (s.snapshot && (src.kind !== "search" || chosen)) {
    const album = src.kind === "album" ? s.snapshot.albums.find((a) => a.id === id) : undefined;
    const folder = src.kind === "folder" ? s.folderById.get(id) : undefined;
    const folders = src.kind === "album" ? (album ? [albumAsFolder(album)] : []) : src.kind === "folder" ? (folder ? [folder] : []) : sortFolders(s.snapshot.folders, "flat", s.folderSort, s.sortReverse);
    const all = !stars && !movies && !places && !found && !s.hidden.size;
    value = [];
    for (const folder of folders) {
      const photos = all
        ? folder.photos
        : folder.photos.filter((p) => (!found || found.has(p)) && (!stars || s.starred.has(p)) && (!movies || s.videos.has(p)) && (!places || s.geotagged.has(p)) && !s.hidden.has(p));
      if (photos.length) value.push({ folder, photos });
    }
  }
  made.set(name, { key, value });
  return value;
}

export function useGroups(src: Source): VisibleFolder[] {
  const only = useNav((n) => n.only);
  return useStore((s) => groupsOf(s, src, only));
}

/** All pictures of some folders as one row, without copying half a million numbers. */
export class Seq {
  /** Each folder's first place in the row, and the row's length at the end. */
  readonly starts: number[] = [0];
  constructor(readonly groups: VisibleFolder[]) {
    for (const g of groups) this.starts.push(this.starts[this.starts.length - 1] + g.photos.length);
  }
  get length() {
    return this.starts[this.starts.length - 1];
  }
  at(place: number): number | undefined {
    if (place < 0 || place >= this.length) return undefined;
    const g = last(this.starts, place);
    return this.groups[g].photos[place - this.starts[g]];
  }
  /** A picture's place, or -1. */
  find(id: number): number {
    const home = useStore.getState().folderOfPhoto.get(id);
    let g = this.groups.findIndex((v) => v.folder.id === home);
    let i = g < 0 ? -1 : this.groups[g].photos.indexOf(id);
    if (i < 0) {
      g = this.groups.findIndex((v) => v.folder.id < 0 && v.photos.includes(id));
      if (g < 0) return -1;
      i = this.groups[g].photos.indexOf(id);
    }
    return this.starts[g] + i;
  }
}

/** The last index whose value is at most `v`, in a rising list that ends with its total. */
export function last(list: ArrayLike<number>, v: number): number {
  let lo = 0;
  let hi = list.length - 2;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (list[mid] <= v) lo = mid;
    else hi = mid - 1;
  }
  return Math.max(0, lo);
}
