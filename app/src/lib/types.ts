export type DownloadState =
  | "queued"
  | "probing"
  | "downloading"
  | "paused"
  | "merging"
  | "completed"
  | "failed"
  | "cancelled";

export type ChunkState = "pending" | "active" | "retrying" | "done" | "failed";

export type ListView = "cards" | "table";

export interface Download {
  id: string;
  url: string;
  filename: string;
  save_dir: string;
  size: number | null;
  bytes: number;
  mime: string | null;
  category: string;
  state: DownloadState;
  error_code: string | null;
  error_message: string | null;
  max_connections: number;
  kind: string;
  page_url: string | null;
  page_title: string | null;
  created_at: number;
  /** Waiting order: higher starts first, 0 joins the end. */
  priority: number;
  started_at: number | null;
  finished_at: number | null;
  /** Why a paused download is paused: null (by the user), "schedule" or "exists". */
  pause_reason: string | null;
  /** This download's own speed limit; null = none. */
  speed_limit_kbps: number | null;
  /** Torrents only: the info hash, and whether the file list is known yet. */
  info_hash?: string | null;
  has_meta?: boolean | null;
  /** Saved as MP3. */
  audio?: boolean;
}

/** Whether a file name is taken in its folder (on disk or by another download), and a free one. */
export interface NameCheck {
  taken: boolean;
  free: string;
}

export interface ChunkView {
  idx: number;
  start: number;
  end: number | null;
  written: number;
  state: ChunkState;
}

export interface Progress {
  id: string;
  bytes: number;
  total: number | null;
  speed_bps: number;
  eta_s: number | null;
  chunks: ChunkView[];
  /** HLS only: finished and total segments. */
  segments?: SegmentProgress;
  /** Torrents only. */
  torrent?: TorrentProgress;
}

export interface TorrentProgress {
  peers_connected: number;
  peers_seen: number;
  up_bps: number;
}

export interface TorrentFile {
  idx: number;
  path: string;
  size: number;
  done: number;
  selected: boolean;
}

export interface PieceMap {
  count: number;
  /** Bitfield as hex, most significant bit first. */
  have_hex: string;
}

export interface TorrentDetail {
  info_hash: string;
  files: TorrentFile[];
  pieces: PieceMap | null;
  trackers: number;
}

export type TorrentInput = { kind: "magnet"; text: string } | { kind: "file"; path: string };

export interface SegmentProgress {
  done: number;
  total: number;
}

export interface Detail {
  download: Download;
  final_url: string | null;
  chunks: ChunkView[];
  header_names: string[];
  torrent?: TorrentDetail;
}

export interface Offer {
  offer_id: string;
  existing_id: string;
  filename: string;
}

/** A drive that is too full for the queue. */
export interface Shortage {
  key: string;
  label: string;
  waiting: number;
  free: number;
  missing: number;
  /** Waiting downloads whose size isn't known. */
  unknown: number;
  /** The downloads that don't fit on it, by id. */
  held: string[];
}

export interface SpaceReport {
  /** The shortest drive first. */
  drives: Shortage[];
  held: string[];
}

export type ExtractStart = { status: "started" } | { status: "no_space"; needed: number; free: number };

/** What "Save on another drive" did. */
export interface Moved {
  moved: number;
  stayed: number;
}

export type UiEvent =
  | { type: "upsert"; download: Download }
  | { type: "removed"; id: string }
  | { type: "progress_batch"; items: Progress[] }
  | { type: "resync" }
  | { type: "space"; report: SpaceReport }
  | { type: "extract_progress"; key: string; done: number; total: number }
  | { type: "extract_done"; key: string; folder: string | null; files: number; links_skipped: number; error: string | null }
  | { type: "reuse_offer"; offer: Offer }
  | { type: "confirm_download"; id: string }
  | { type: "torrent_metadata"; id: string }
  | { type: "focus"; id: string }
  | { type: "tools_progress"; stage: string; done: number; total: number }
  | { type: "exists_prompt"; id: string; name: string }
  | { type: "ask_open"; id: string }
  | { type: "after_queue_pending"; action: Exclude<AfterQueue, "nothing">; seconds: number }
  | { type: "after_queue_cancelled" }
  | { type: "after_queue_done" }
  | { type: "shutdown_failed"; message: string }
  | { type: "update_available"; version: string; notes: string; date: string }
  | { type: "update_progress"; percent: number | null }
  | { type: "update_ready"; version: string }
  | { type: "update_failed"; message: string };

/** A newer ODM. `notes` is plain text; `date` is RFC 3339 or empty. */
export interface UpdateInfo {
  version: string;
  notes: string;
  date: string;
}

/** What the updater knows; `supported` is false in a build without the update key. */
export interface UpdateStatus {
  supported: boolean;
  current: string;
  last_checked_ms: number | null;
  available: UpdateInfo | null;
  dismissed: boolean;
  downloading: boolean;
  ready: boolean;
}

/** A finished download whose file name is taken, waiting for Replace, Keep both or Cancel. */
export interface ExistsPrompt {
  id: string;
  name: string;
}

export type ExistsChoice = "replace" | "keep_both" | "cancel";

/** The video tools ODM can use, found the way the engine finds them; null = not found. */
export interface ToolsStatus {
  ffmpeg: ToolInfo | null;
  ytdlp: ToolInfo | null;
  deno: ToolInfo | null;
}

/** A tool that was found: its version and where from ("Settings", "ODM", "PATH" or "winget"). */
export interface ToolInfo {
  version: string;
  source: string;
}

export interface Settings {
  download_dir: string;
  category_folders: Record<string, string>;
  max_concurrent: number;
  max_connections: number;
  max_attempts: number;
  speed_limit_kbps: number;
  connect_timeout_s: number;
  read_timeout_s: number;
  ffmpeg_path: string;
  ytdlp_path: string;
  capture_enabled: boolean;
  min_capture_bytes: number;
  skip_hosts: string[];
  close_to_tray: boolean;
  start_minimized: boolean;
  confirm_browser_downloads: boolean;
  /** The first-run welcome screen has been completed. */
  onboarding_done: boolean;
  start_with_windows: boolean;
  notify_complete: boolean;
  notify_failed: boolean;
  prevent_sleep: boolean;
  /** Off: every type is saved straight into download_dir. */
  sort_by_type: boolean;
  on_exists: OnExists;
  on_complete: OnComplete;
  start_mode: StartMode;
  /** Remove finished downloads from the list after this many days; 0 = never. */
  history_days: number;
  limit_schedule: Schedule;
  queue_schedule: Schedule;
  /** ODM slows itself when the user's other internet use needs the line. */
  polite_mode: boolean;
  /** When polite mode applies, if enabled. */
  polite_schedule: Schedule;
  after_queue: AfterQueue;
  /** File extensions left to the browser, lower case without the dot. */
  skip_types: string[];
  video_quality: VideoQuality;
  video_container: VideoContainer;
  video_subtitles: boolean;
  ytdlp_auto_update: boolean;
  proxy_mode: ProxyMode;
  /** Used when proxy_mode is "manual": http://host:port or socks5://host:port. */
  proxy_url: string;
  /** Empty = ODM's default User-Agent. */
  user_agent: string;
  update_check: boolean;
  update_install: UpdateInstall;
  list_view: ListView;
  /** 0 until the first run picks one. */
  torrent_port: number;
  torrent_upnp: boolean;
  /** KB/s while downloading; null = unlimited, 0 = no upload. */
  torrent_upload_kbps: number | null;
  torrent_max_peers: number;
}

export type OnExists = "rename" | "overwrite" | "ask";
export type OnComplete = "nothing" | "open_folder" | "open_file" | "ask";
export type StartMode = "now" | "paused";
export type AfterQueue = "nothing" | "sleep" | "shutdown" | "quit";
export type VideoQuality = "best" | "1080p" | "720p" | "480p" | "audio";
export type VideoContainer = "mp4" | "mkv";
export type ProxyMode = "system" | "none" | "manual";
export type UpdateInstall = "ask" | "auto";

/** A weekly window. days: Monday (0) to Sunday (6). from/to: local "HH:MM"; to < from crosses midnight. */
export interface Schedule {
  enabled: boolean;
  days: boolean[];
  from: string;
  to: string;
}

export interface AddArgs {
  url: string;
  filename?: string | null;
  save_dir?: string | null;
  connections?: number | null;
  category?: string | null;
  checksum?: string | null;
  start_paused?: boolean;
  /** "Start now": start whatever "Start new downloads" says, even while the queue schedule is closed. */
  start_now?: boolean;
  /** HLS: the chosen quality of a master playlist. */
  variant_url?: string | null;
  /** HLS: add `url` as a video stream. */
  stream?: boolean;
  /** Site page (YouTube, Facebook…): add `url` as a video downloaded with yt-dlp. */
  page?: boolean;
  /** This download's own speed limit in KB/s; null = none. Plain files only. */
  speed_limit_kbps?: number | null;
  /** Site pages: this download's own video choices; what it leaves out follows the settings. */
  video_override?: { quality?: VideoQuality; subtitles?: boolean } | null;
}

export interface ConfirmArgs {
  id: string;
  filename?: string | null;
  save_dir?: string | null;
  action: "start" | "later" | "cancel";
  /** Torrents: the files to download; omitted keeps the selection. */
  files?: number[] | null;
}

export interface Suggestion {
  filename: string;
  size: number | null;
  category: string;
  resumable: boolean;
  variants: Variant[];
  is_stream: boolean;
  /** `url` is a page of a video site; yt-dlp finds the media. */
  is_page: boolean;
  /** A YouTube page that lists many videos: ODM won't download it. */
  many_videos?: boolean;
}

export interface Variant {
  url: string;
  bandwidth: number;
  resolution: string | null;
  label: string;
}

export interface BatchResult {
  added: string[];
  rejected: string[];
}

export type CheckStatus = "ok" | "missing" | "wrong_path" | "broken";

export interface BrowserCheck {
  browser: string;
  status: CheckStatus;
  detail: string;
}

export interface IntegrationStatus {
  host_found: boolean;
  pipe_running: boolean;
  browsers: BrowserCheck[];
  /** Epoch ms of the last request from a browser. */
  last_contact_ms: number | null;
  last_command: string | null;
  /** The version the extension last sent; "" for one too old to say it. */
  extension_version: string | null;
  /** That extension is older than this ODM. */
  extension_old: boolean;
}

/** Store listings of the extension; null = not published yet. */
export interface StoreLinks {
  chrome_web_store_id: string | null;
  edge_addons_id: string | null;
  amo_url: string | null;
}
