import { Fragment, useEffect, useRef, useState } from "react";
import L from "leaflet";
import "leaflet/dist/leaflet.css";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api, Photo } from "../api";
import { useThumbImage } from "../editedThumbs";
import { fmtBytes, fmtDateTime } from "../format";
import { useStore } from "../store";
import { CloseIcon } from "./Icons";

function PropsThumb({ id }: { id: number }) {
  const { src, style } = useThumbImage(id);
  // A new element for each picture: one that failed to load must not hide the next.
  return (
    <img
      key={`${id}:${src}`}
      src={src}
      style={style}
      alt=""
      draggable={false}
      onLoad={(e) => (e.currentTarget.style.visibility = "")}
      onError={(e) => (e.currentTarget.style.visibility = "hidden")}
    />
  );
}

export function usePhoto(id: number | null): Photo | null {
  const [photo, setPhoto] = useState<Photo | null>(null);
  // Fetched again when the library changes (an adjusted date, a rename, a Save).
  const snapshot = useStore((s) => s.snapshot);
  useEffect(() => {
    if (id == null) {
      setPhoto(null);
      return;
    }
    let live = true;
    api.getPhoto(id).then((p) => live && setPhoto(p)).catch(() => live && setPhoto(null));
    return () => {
      live = false;
    };
  }, [id, snapshot]);
  return photo;
}

// Full EXIF lists already read, by picture and file date (a changed file is read again).
const fullExif = new Map<string, [string, string][]>();

/** Every EXIF field of the picture, read from the file; the scan's shorter list until then. */
function useExifRows(photo: Photo | null): [string, string][] {
  const key = photo ? `${photo.id}:${photo.mtime}:${photo.size}` : "";
  const [, setTick] = useState(0);
  useEffect(() => {
    if (!photo || fullExif.has(key)) return;
    let live = true;
    api
      .photoProperties(photo.id)
      .then((rows) => {
        if (fullExif.size > 500) fullExif.clear();
        fullExif.set(key, rows);
        if (live) setTick((t) => t + 1);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [key]); // eslint-disable-line react-hooks/exhaustive-deps
  return fullExif.get(key) ?? photo?.exif ?? [];
}

const DATE_ROWS = ["Camera Date", "Digitized Date", "Modified Date"];
/** The GPS fields (scanner.rs property_rows): the map goes after the last of them. */
const GPS_ROWS = new Set(["Latitude", "Longitude", "Altitude", "GPS Date", "GPS Time", "Image Direction", "GPS Speed", "Map Datum", "GPS Version"]);

/** Where the picture was taken (latitude, longitude), when it has a GPS position. */
function useGps(photo: Photo | null): [number, number] | null {
  const [pos, setPos] = useState<{ id: number; at: [number, number] | null } | null>(null);
  useEffect(() => {
    if (!photo) return;
    let live = true;
    api
      .places([photo.id])
      .then((list) => live && setPos({ id: photo.id, at: list.length ? [list[0][1], list[0][2]] : null }))
      .catch(() => live && setPos({ id: photo.id, at: null }));
    return () => {
      live = false;
    };
  }, [photo]);
  return photo && pos && pos.id === photo.id ? pos.at : null;
}

/** A small map of where the picture was taken; clicking it opens the place in Google Maps. */
function GpsMap({ lat, lon }: { lat: number; lon: number }) {
  const host = useRef<HTMLDivElement>(null);
  const map = useRef<{ m: L.Map; pin: L.CircleMarker } | null>(null);
  const [offline, setOffline] = useState(false);
  useEffect(() => {
    const m = L.map(host.current!, {
      zoomControl: false,
      attributionControl: false,
      dragging: false,
      scrollWheelZoom: false,
      doubleClickZoom: false,
      boxZoom: false,
      keyboard: false,
      touchZoom: false,
    });
    const tiles = L.tileLayer("https://tile.openstreetmap.org/{z}/{x}/{y}.png", { maxZoom: 19 }).addTo(m);
    let failed = 0;
    tiles.on("tileerror", () => ++failed > 3 && setOffline(true));
    tiles.on("tileload", () => setOffline(false));
    const pin = L.circleMarker([0, 0], { radius: 7, color: "#fff", weight: 2, fillColor: "#e2241b", fillOpacity: 1 }).addTo(m);
    map.current = { m, pin };
    const ro = new ResizeObserver(() => m.invalidateSize());
    ro.observe(host.current!);
    return () => {
      ro.disconnect();
      m.remove();
      map.current = null;
    };
  }, []);
  useEffect(() => {
    map.current?.pin.setLatLng([lat, lon]);
    map.current?.m.setView([lat, lon], 14, { animate: false });
  }, [lat, lon]);
  const url = `https://www.google.com/maps/search/?api=1&query=${lat.toFixed(6)},${lon.toFixed(6)}`;
  return (
    <div className="prop gps-map">
      <div className="k">Map</div>
      <button className="gps-map-box" title={"Open in Google Maps\nThe place this picture was taken, in your web browser"} onClick={() => void openUrl(url)}>
        <div ref={host} className="gps-map-tiles" />
        {offline && <span className="gps-map-offline">The map needs an internet connection.</span>}
      </button>
      <button className="gps-map-link" onClick={() => void openUrl(url)}>
        {lat.toFixed(5)}, {lon.toFixed(5)} · Open in Google Maps ↗
      </button>
    </div>
  );
}

export default function PropertiesPanel() {
  const toggleProps = useStore((s) => s.toggleProps);
  const id = useStore((s) => (s.view === "edit" ? s.editId : s.selected.size === 1 ? s.anchor : null));
  const photo = usePhoto(id);
  const exif = useExifRows(photo);
  // File Date follows the camera's dates, as in Picasa.
  const dateAt = exif.reduce((at, [k], i) => (DATE_ROWS.includes(k) ? i + 1 : at), 0);
  const gps = useGps(photo);
  const gpsAt = exif.reduce((at, [k], i) => (i >= dateAt && GPS_ROWS.has(k) ? i : at), -1);
  const mapEl = gps ? <GpsMap key="gps-map" lat={gps[0]} lon={gps[1]} /> : null;

  return (
    <div className="props">
      <div className="props-head">
        Properties
        <button onClick={toggleProps} title="Close">
          <CloseIcon />
        </button>
      </div>
      {photo ? (
        <>
          <div className="props-thumb">
            <PropsThumb id={photo.id} />
          </div>
          <div className="props-title">Properties of {photo.name}:</div>
          <div className="props-list">
            <Prop k="Location" v={photo.path} />
            <Prop k="File Size" v={fmtBytes(photo.size)} />
            {photo.width > 0 && <Prop k="Dimensions" v={`${photo.width} x ${photo.height} pixels`} />}
            {photo.dateAdjusted && photo.taken != null && <Prop k="Adjusted Date" v={fmtDateTime(photo.taken)} />}
            {exif.slice(0, dateAt).map(([k, v], i) => (
              <Prop key={i + k} k={k} v={v} />
            ))}
            <Prop k="File Date" v={fmtDateTime(photo.mtime)} />
            {exif.slice(dateAt).map(([k, v], i) => (
              <Fragment key={i + k}>
                <Prop k={k} v={v} />
                {dateAt + i === gpsAt && mapEl}
              </Fragment>
            ))}
            {photo.caption && <Prop k="Caption" v={photo.caption} />}
            {gpsAt < 0 && mapEl}
          </div>
        </>
      ) : (
        <div className="props-title" style={{ fontWeight: 400 }}>
          Select an item to show the properties.
        </div>
      )}
    </div>
  );
}

function Prop({ k, v }: { k: string; v: string }) {
  return (
    <div className="prop">
      <div className="k">{k}</div>
      <div className="v">{v}</div>
    </div>
  );
}
