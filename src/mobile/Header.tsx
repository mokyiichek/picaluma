import { useRef, useState } from "react";
import { useStore } from "../store";
import SortSheet from "./SortSheet";
import { ClearIcon, ListFlatIcon, MovieIcon, PinIcon, SearchIcon, SortIcon, StarIcon, WrenchIcon } from "../components/Icons";

/** Panel button, search and filters: the desktop toolbar, made for a thumb. */
export default function Header({ onMenu }: { onMenu: () => void }) {
  const query = useStore((s) => s.query);
  const search = useStore((s) => s.search);
  const runSearch = useStore((s) => s.runSearch);
  const clearSearch = useStore((s) => s.clearSearch);
  const starred = useStore((s) => s.starredOnly);
  const movies = useStore((s) => s.videoOnly);
  const geo = useStore((s) => s.geoOnly);
  const [filters, setFilters] = useState(false);
  const [sorting, setSorting] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const on = starred || movies || geo;

  return (
    <header className="m-header">
      <div className="m-bar">
        <button className="m-icon" onClick={onMenu} aria-label="Folders">
          <ListFlatIcon size={22} />
        </button>
        <label className="m-search">
          <SearchIcon size={16} />
          <input
            ref={input}
            value={query}
            placeholder="Search"
            enterKeyHint="search"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            onChange={(e) => runSearch(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && input.current?.blur()}
          />
          {query && (
            <button className="m-clear" onClick={clearSearch} aria-label="Clear the search">
              <ClearIcon size={16} />
            </button>
          )}
        </label>
        <button className={`m-icon${sorting ? " on" : ""}`} onClick={() => setSorting(true)} aria-label="Sort">
          <SortIcon size={22} />
        </button>
        <button className={`m-icon${filters || on ? " on" : ""}`} onClick={() => setFilters(!filters)} aria-label="Filters">
          <WrenchIcon size={22} />
        </button>
      </div>
      {(filters || on) && (
        <div className="m-filters">
          <span>Filters</span>
          <button className={starred ? "on" : ""} onClick={() => useStore.getState().setStarredOnly(!starred)}>
            <StarIcon size={16} /> Starred
          </button>
          <button className={movies ? "on" : ""} onClick={() => useStore.getState().setVideoOnly(!movies)}>
            <MovieIcon size={16} /> Movies
          </button>
          <button className={geo ? "on" : ""} onClick={() => useStore.getState().setGeoOnly(!geo)}>
            <PinIcon size={16} /> Places
          </button>
        </div>
      )}
      {search && (
        <div className="m-found">
          {search.ids.size.toLocaleString()} pictures ({search.seconds.toFixed(3)} seconds)
        </div>
      )}
      {sorting && <SortSheet onClose={() => setSorting(false)} />}
    </header>
  );
}
