import { useStore } from "../store";
import { fmtBytes, plural } from "../format";
import { recordEdits } from "../undo";
import { isPicture } from "../store";
import { ClearSelIcon, PicturesIcon, RotateIcon, StarIcon } from "../components/Icons";
import { thumbUrl } from "../api";

/** Turns pictures (kept in Picaluma's library; the originals don't change). */
export function rotatePictures(ids: number[], deg: number) {
  const s = useStore.getState();
  const pics = ids.filter((id) => isPicture(s, id));
  recordEdits("Rotate", pics, () => {
    for (const id of pics) s.setPhotoEdits(id, [...(s.edits.get(id) ?? []), { op: "rotate", v: deg }]);
  });
}

/** The blue status line, and the picture tray while pictures are selected. */
export default function MobileTray() {
  const selected = useStore((s) => s.selected);
  const viewing = useStore((s) => s.view === "edit");
  const folder = useStore((s) => (s.currentFolderId != null ? s.folderById.get(s.currentFolderId) : undefined));
  const scan = useStore((s) => s.scan);
  const total = useStore((s) => s.snapshot?.totalPhotos ?? 0);
  const allStarred = useStore((s) => s.selected.size > 0 && [...s.selected].every((id) => s.starred.has(id)));
  const ids = [...selected];
  const s = useStore.getState;

  if (!ids.length || viewing) {
    const text = scan.scanning && scan.photosFound ? `Reading… ${scan.photosFound.toLocaleString()} pictures` : folder ? `${plural(folder.photos.length, "picture")}${folder.bytes ? `   ${fmtBytes(folder.bytes)}` : ""}` : "";
    return (
      <footer className="m-status">
        <span>{text}</span>
        <span>{total ? `${total.toLocaleString()} in all` : ""}</span>
      </footer>
    );
  }
  return (
    <footer className="m-tray">
      <div className="m-stack">
        {ids.slice(-3).map((id, i) => (
          <img key={id} src={thumbUrl(id)} style={{ transform: `translateX(${i * 6}px) rotate(${(i - 1) * 6}deg)` }} alt="" />
        ))}
      </div>
      <span className="m-count">{ids.length.toLocaleString()}</span>
      <button className="m-act" onClick={() => s().toggleStar(ids)}>
        <StarIcon size={22} filled={allStarred} />
        Star
      </button>
      <button className="m-act" onClick={() => rotatePictures(ids, 90)}>
        <RotateIcon size={22} dir="right" />
        Rotate
      </button>
      <button className="m-act" onClick={() => s().setAlbumPicker(ids)}>
        <PicturesIcon size={22} />
        Album
      </button>
      <button className="m-act" onClick={() => s().clearSelection()}>
        <ClearSelIcon size={22} />
        Clear
      </button>
    </footer>
  );
}
