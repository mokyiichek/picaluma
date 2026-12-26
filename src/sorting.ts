/** The one standard for sorting, on the desktop and on phones, for folders, pictures and albums:
 *  dates newest first, names A to Z, sizes biggest first. Reversed is the opposite. Menus always
 *  list Date, Recent Changes, Name, Size, and say which way it goes. The core sorts pictures the same way (build_snapshot in commands.rs). */
export function directions(sort: string): [standard: string, reversed: string] {
  switch (sort) {
    case "name":
      return ["A to Z", "Z to A"];
    case "size":
      return ["Biggest First", "Smallest First"];
    case "added":
      return ["First Added First", "Last Added First"];
    default: // "created", "updated", "modified", "date", ""
      return ["Newest First", "Oldest First"];
  }
}
