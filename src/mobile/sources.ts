import { invoke } from "@tauri-apps/api/core";

/** "all", "some" (the user picked some pictures), "no" or "ask" (not asked yet). */
export type PhoneAccess = "all" | "some" | "no" | "ask";

export interface DriveFolder {
  path: string;
  name: string;
}

export interface DriveStatus {
  /** This build can sign in to Dropbox. */
  available: boolean;
  signedIn: boolean;
  account: string;
  folders: DriveFolder[];
}

export const sources = {
  phoneAccess: () => invoke<PhoneAccess>("phone_access"),
  phoneAsk: () => invoke<PhoneAccess>("phone_ask"),
  refresh: () => invoke<void>("sources_refresh"),
  /** A drive's streaming address for a movie; null: play it from Picaluma. */
  mediaUrl: (id: number) => invoke<string | null>("media_url", { id }),
  originalName: (id: number) => invoke<string | null>("original_name", { id }),
  driveStatus: () => invoke<DriveStatus>("drive_status"),
  driveSignIn: () => invoke<string>("drive_sign_in"),
  driveSignOut: () => invoke<void>("drive_sign_out"),
  driveDirs: (path: string) => invoke<DriveFolder[]>("drive_dirs", { path }),
  driveAdd: (path: string, name: string) => invoke<void>("drive_add", { path, name }),
  driveRemove: (path: string) => invoke<void>("drive_remove", { path }),
};

export const isPhoneFolder = (path: string) => path.startsWith("phone:");
export const isDriveFolder = (path: string) => path.startsWith("dropbox:");
