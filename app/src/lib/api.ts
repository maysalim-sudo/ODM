import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type {
  AddArgs,
  BatchResult,
  ConfirmArgs,
  Detail,
  Download,
  ExistsChoice,
  ExtractStart,
  IntegrationStatus,
  Moved,
  NameCheck,
  Offer,
  Settings,
  SpaceReport,
  StoreLinks,
  Suggestion,
  ToolsStatus,
  TorrentFile,
  TorrentInput,
  UiEvent,
  UpdateStatus,
} from "./types";

export const listDownloads = () => invoke<Download[]>("list_downloads");
export const getDetail = (id: string) => invoke<Detail | null>("get_detail", { id });
export const addDownload = (args: AddArgs) => invoke<string>("add_download", { args });
export const addBatch = (text: string, saveDir: string | null) =>
  invoke<BatchResult>("add_batch", { text, saveDir });
export const suggest = (url: string) => invoke<Suggestion>("suggest", { url });
export const addTorrent = (input: TorrentInput) =>
  invoke<{ id: string; existing: boolean }>("add_torrent", { input });
export const torrentFiles = (id: string) => invoke<TorrentFile[]>("torrent_files", { id });
export const setTorrentFiles = (id: string, selected: number[]) =>
  invoke<void>("set_torrent_files", { id, selected });
export const pickTorrentFile = () => invoke<string | null>("pick_torrent_file");

/** Calls `cb` with the `.torrent` files dropped on the window. */
export function onTorrentDrop(cb: (paths: string[]) => void): Promise<UnlistenFn> {
  return getCurrentWebview().onDragDropEvent((e) => {
    if (e.payload.type !== "drop") return;
    const torrents = e.payload.paths.filter((p) => /\.torrent$/i.test(p));
    if (torrents.length > 0) cb(torrents);
  });
}
export const pause = (ids: string[]) => invoke<void>("pause", { ids });
export const resume = (ids: string[]) => invoke<void>("resume", { ids });
export const cancel = (ids: string[], deleteFile: boolean) => invoke<void>("cancel", { ids, deleteFile });
export const remove = (ids: string[], deleteFile: boolean) => invoke<void>("remove", { ids, deleteFile });
export const pauseAll = () => invoke<void>("pause_all");
export const reorderQueue = (ids: string[]) => invoke<void>("reorder_queue", { ids });
export const resumeAll = () => invoke<void>("resume_all");
/** Which waiting downloads don't fit on their drives. */
export const spaceStatus = () => invoke<SpaceReport>("space_status");
/** Saves the waiting downloads of a drive in `dir` instead; those that have started stay. */
export const moveWaiting = (drive: string, dir: string) => invoke<Moved>("move_waiting", { drive, dir });
/** Extracts a finished zip set into one new folder; its progress and end arrive as events. */
export const extractStart = (key: string, ids: string[], parent: string | null) => invoke<ExtractStart>("extract_start", { key, ids, parent });
export const extractCancel = () => invoke<void>("extract_cancel");
export const openExtracted = (key: string) => invoke<void>("open_extracted", { key });
export const getSettings = () => invoke<Settings>("get_settings");
export const saveSettings = (settings: Settings) => invoke<Settings>("save_settings", { settings });
export const openFile = (id: string) => invoke<void>("open_file", { id });
export const openFolder = (id: string) => invoke<void>("open_folder", { id });
/** Opens the web page a download came from, so a fresh link can be copied. */
export const openPage = (id: string) => invoke<void>("open_page", { id });
export const pickFolder = (start: string | null) => invoke<string | null>("pick_folder", { start });
export const listOffers = () => invoke<Offer[]>("list_offers");
export const resolveOffer = (offerId: string, reuse: boolean) => invoke<string>("resolve_offer", { offerId, reuse });
export const listPendingConfirms = () => invoke<string[]>("list_pending_confirms");
export const confirmDownload = (args: ConfirmArgs) => invoke<void>("confirm_download", { args });
export const refreshUrl = (id: string, url: string) => invoke<void>("refresh_url", { id, url });
export const integrationStatus = () => invoke<IntegrationStatus>("integration_status");
/** Resolves with the ODM version that answered through the browser helper. */
export const integrationTest = () => invoke<string>("integration_test");
export const integrationRepair = () => invoke<IntegrationStatus>("integration_repair");
export const updateExtension = () => invoke<void>("update_extension");
export const openExtensionFolder = (kind: "chromium" | "firefox") => invoke<void>("open_extension_folder", { kind });

/** Opens the browser on its extensions page (chrome://extensions and the like). */
export const openBrowserExtensionsPage = (browser: string) => invoke<void>("open_browser_extensions_page", { browser });
/** Opens a store listing in the chosen browser (only the Chrome, Edge and Firefox stores are accepted). */
export const openStorePage = (browser: string, url: string) => invoke<void>("open_store_page", { browser, url });
export const storeLinks = () => invoke<StoreLinks>("store_links");

export const toolsStatus = () => invoke<ToolsStatus>("tools_status");
/** What of ODM's own video tools has a newer version; rejects when GitHub couldn't be asked. */
/** Whether `name` is taken in `dir` (on disk or among `others`), and a free name. */
export const nameCheck = (dir: string, name: string, others: string[]) => invoke<NameCheck>("name_check", { dir, name, others });
/** A waiting file's size from its server; null when it can't be known before it runs. */
export const measureDownload = (id: string) => invoke<number | null>("measure_download", { id });
/** Free bytes on the drive that holds `dir`; null when unknown. */
export const freeSpace = (dir: string) => invoke<number | null>("free_space", { dir });
export const toolsOutdated = () => invoke<string[]>("tools_outdated");
/** Downloads FFmpeg, yt-dlp and Deno; progress arrives as `tools_progress` events. */
export const toolsInstall = () => invoke<ToolsStatus>("tools_install");

export function onEvent(cb: (ev: UiEvent) => void): Promise<UnlistenFn> {
  return listen<UiEvent>("odm://event", (e) => cb(e.payload));
}

/** Commands reject with a plain string; anything else gets a generic message. */
export function errorText(e: unknown): string {
  return typeof e === "string" ? e : "Something went wrong. Check the log for details.";
}

/** Picks a program (.exe), starting next to `start` when given. */
export const pickProgram = (start: string | null) => invoke<string | null>("pick_program", { start });
/** The settings a new install starts with. */
export const defaultSettings = () => invoke<Settings>("default_settings");
export const openAppFolder = (kind: "logs" | "data") => invoke<void>("open_app_folder", { kind });
/** The answer to "<name> already exists". */
export const answerExists = (id: string, choice: ExistsChoice) => invoke<void>("answer_exists", { id, choice });
/** A download's own speed limit in KB/s; null removes it. */
export const setDownloadLimit = (id: string, kbps: number | null) => invoke<void>("set_download_limit", { id, kbps });
/** Cancels the "When the queue is done" countdown (sleep, shut down or quit). */
export const cancelAfterQueue = () => invoke<void>("cancel_after_queue");

/** The saved settings, sent after every save from the Settings page, the speed chip or the tray. */
export function onSettings(cb: (s: Settings) => void): Promise<UnlistenFn> {
  return listen<Settings>("odm://settings", (e) => cb(e.payload));
}
/** The tray asks for the Settings page, at a section (for example "speed"). */
export function onOpenSettings(cb: (section: string) => void): Promise<UnlistenFn> {
  return listen<string>("odm://open-settings", (e) => cb(e.payload));
}

/** What the updater knows: the version found, whether it is downloaded, when ODM last checked. */
export const updateStatus = () => invoke<UpdateStatus>("update_status");
/** "Check now"; rejects with a sentence when the check fails or the build has no updates. */
export const updateCheck = () => invoke<UpdateStatus>("update_check");
/** "Later": hides the banner until a newer version is out. */
export const updateDismiss = (version: string) => invoke<void>("update_dismiss", { version });
/** Downloads the update if needed, pauses the downloads and runs the installer, which restarts ODM. */
export const updateInstall = () => invoke<void>("update_install");
