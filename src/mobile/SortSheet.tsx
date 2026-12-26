import { api } from "../api";
import { selectAlbum, useStore } from "../store";
import { directions } from "../sorting";

type Choice = [label: string, on: boolean, pick: () => void, disabled?: boolean];

/** The desktop's folder order and Folder › Sort Folder By, in one sheet. Both are remembered:
 *  the folder order on this phone, the pictures' order with their folder. */
export default function SortSheet({ onClose }: { onClose: () => void }) {
  const sort = useStore((s) => s.folderSort);
  const reverse = useStore((s) => s.sortReverse);
  const album = useStore(selectAlbum);
  const folder = useStore((s) => (s.currentFolderId != null ? s.folderById.get(s.currentFolderId) : undefined));
  // The phone's photo library doesn't tell file sizes; Dropbox does.
  const sizes = useStore((s) => !!s.snapshot?.folders.some((f) => f.bytes > 0));
  const setSort = useStore.getState().setFolderSort;

  const folders: Choice[] = [
    ["Date", sort === "created", () => setSort("created", false)],
    ["Recent Changes", sort === "updated", () => setSort("updated", false)],
    ["Name", sort === "name", () => setSort("name", false)],
    ["Size", sort === "size", () => setSort("size", false), !sizes],
  ];

  const here = album ?? folder;
  const by = here?.sort ?? "";
  const back = !!here?.reverse;
  const apply = (sort: string, rev: boolean) =>
    here && api.setSort(album ? -album.id : here.id, sort, rev).then(() => useStore.getState().loadSnapshot());
  const pictures: Choice[] = [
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
        {!album && (
          <>
            <h3>Sort Folders By</h3>
            <div>{folders.map(row)}</div>
            <div className="m-ways">{ways(sort, reverse, (r) => setSort(sort, r)).map(row)}</div>
          </>
        )}
        {here && (
          <>
            <h3>Sort Pictures in {here.name} By</h3>
            <div>{pictures.map(row)}</div>
            <div className="m-ways">{ways(album && by === "" ? "added" : by, back, (r) => apply(by, r)).map(row)}</div>
          </>
        )}
        <button className="m-button" onClick={onClose}>
          Done
        </button>
      </div>
    </div>
  );
}
