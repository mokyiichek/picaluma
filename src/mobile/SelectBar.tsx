import { isPicture, useStore } from "../store";
import { recordEdits } from "../undo";
import { AddGlyph, RotateGlyph, StarGlyph } from "./icons";

/** Turns pictures (kept in Picaluma's library; the originals don't change). */
export function rotatePictures(ids: number[], deg: number) {
  const s = useStore.getState();
  const pics = ids.filter((id) => isPicture(s, id));
  recordEdits("Rotate", pics, () => {
    for (const id of pics) s.setPhotoEdits(id, [...(s.edits.get(id) ?? []), { op: "rotate", v: deg }]);
  });
}

/** What to do with the selected pictures, in place of the tabs. */
export default function SelectBar() {
  const selected = useStore((s) => s.selected);
  const starred = useStore((s) => s.selected.size > 0 && [...s.selected].every((id) => s.starred.has(id)));
  const s = useStore.getState;
  const none = !selected.size;
  return (
    <nav className="m-tabs">
      <button disabled={none} className={starred ? "m-gold" : ""} onClick={() => s().toggleStar([...selected])}>
        <StarGlyph size={26} filled={starred} />
        Star
      </button>
      <button disabled={none} onClick={() => rotatePictures([...selected], 90)}>
        <RotateGlyph size={26} />
        Rotate
      </button>
      <button disabled={none} onClick={() => s().setAlbumPicker([...selected])}>
        <AddGlyph size={26} />
        Add to Album
      </button>
    </nav>
  );
}
