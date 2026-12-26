import { api } from "../api";
import { useStore } from "../store";
import { directions } from "../sorting";

type Choice = [label: string, on: boolean, pick: () => void, disabled?: boolean];

/** The desktop's folder order and Folder › Sort Folder By, in one sheet. Both are remembered:
 *  the folder order on this phone, the pictures' order with their folder or album (`here`, an
 *  album's number is negative). */
export default function SortSheet({ folders, here, onClose }: { folders: boolean; here: number | null; onClose: () => void }) {
  const sort = useStore((s) => s.folderSort);
  const reverse = useStore((s) => s.sortReverse);
  const album = useStore((s) => (here != null && here < 0 ? s.snapshot?.albums.find((a) => a.id === -here) : undefined));
  const folder = useStore((s) => (here != null && here > 0 ? s.folderById.get(here) : undefined));
  // The phone's photo library doesn't tell file sizes; Dropbox does.
  const sizes = useStore((s) => !!s.snapshot?.folders.some((f) => f.bytes > 0));
  const setSort = useStore.getState().setFolderSort;

  const byFolder: Choice[] = [
    ["Date", sort === "created", () => setSort("created", false)],
    ["Recent Changes", sort === "updated", () => setSort("updated", false)],
    ["Name", sort === "name", () => setSort("name", false)],
    ["Size", sort === "size", () => setSort("size", false), !sizes],
  ];

  const one = album ?? folder;
  const by = one?.sort ?? "";
  const apply = (sort: string, rev: boolean) => here != null && api.setSort(here, sort, rev).then(() => useStore.getState().loadSnapshot());
  const byPicture: Choice[] = [
    ...(album ? ([["Order Added", by === "", () => apply("", false)]] as Choice[]) : []),
    ["Date", by === (album ? "date" : ""), () => apply(album ? "date" : "", false)],
    ["Recent Changes", by === "modified", () => apply("modified", false)],
    ["Name", by === "name", () => apply("name", false)],
    ["Size", by === "size", () => apply("size", false), !album && !folder?.bytes],
  ];

  const ways = (by: string, reversed: boolean, pick: (reversed: boolean) => void): Choice[] =>
    directions(by).map((label, i) => [label, reversed === (i === 1), () => pick(i === 1)]);

  const row = ([label, on, pick, disabled]: Choice) => (
    <button key={label} className={on ? "on" : ""} disabled={disabled} onClick={pick} aria-pressed={on}>
      {label}
    </button>
  );
  return (
    <div className="m-sheetwrap" onClick={onClose}>
      <div className="m-sheet" onClick={(e) => e.stopPropagation()}>
        <i className="m-grip" />
        {folders && (
          <>
            <h3>Sort Folders By</h3>
            <div className="m-choices">{byFolder.map(row)}</div>
            <div className="m-ways">{ways(sort, reverse, (r) => setSort(sort, r)).map(row)}</div>
          </>
        )}
        {one && (
          <>
            <h3>Sort Pictures in {one.name} By</h3>
            <div className="m-choices">{byPicture.map(row)}</div>
            <div className="m-ways">{ways(album && by === "" ? "added" : by, !!one.reverse, (r) => apply(by, r)).map(row)}</div>
          </>
        )}
        <button className="m-button" onClick={onClose}>
          Done
        </button>
      </div>
    </div>
  );
}
