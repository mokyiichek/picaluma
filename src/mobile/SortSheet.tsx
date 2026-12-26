import { api } from "../api";
import { selectAlbum, useStore } from "../store";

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
    ["Date", sort === "created", () => setSort("created", reverse)],
    ["Recent changes", sort === "updated", () => setSort("updated", reverse)],
    ["Name", sort === "name", () => setSort("name", reverse)],
    ["Size", sort === "size", () => setSort("size", reverse), !sizes],
    ["Reverse", reverse, () => setSort(sort, !reverse)],
  ];

  const here = album ?? folder;
  const by = here?.sort ?? "";
  const back = !!here?.reverse;
  const apply = (sort: string, rev: boolean) =>
    here && api.setSort(album ? -album.id : here.id, sort, rev).then(() => useStore.getState().loadSnapshot());
  const pictures: Choice[] = [
    ...(album ? ([["Order added", by === "", () => apply("", back)]] as Choice[]) : []),
    ["Date", by === (album ? "date" : ""), () => apply(album ? "date" : "", back)],
    ["Name", by === "name", () => apply("name", back)],
    ["Size", by === "size", () => apply("size", back), !album && !folder?.bytes],
    ["Reverse", back, () => apply(by, !back)],
  ];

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
            <h3>Sort folders by</h3>
            <div>{folders.map(row)}</div>
          </>
        )}
        {here && (
          <>
            <h3>Sort pictures in {here.name} by</h3>
            <div>{pictures.map(row)}</div>
          </>
        )}
        <button className="m-button" onClick={onClose}>
          Done
        </button>
      </div>
    </div>
  );
}
