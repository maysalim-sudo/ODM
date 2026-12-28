use crate::messages::user_message;
use crate::offers::OfferDto;
use crate::settings::AfterQueue;
use odm_core::{DownloadState, ErrorKind, OdmError};
use odm_engine::{ChunkView, ChunkViewState, ProgressSnapshot};
use odm_store::{ChunkRecord, DownloadRecord};
use serde::Serialize;

/// One row of the download list, as the UI sees it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DownloadDto {
    pub id: String,
    pub url: String,
    pub filename: String,
    pub save_dir: String,
    pub size: Option<u64>,
    pub bytes: u64,
    pub mime: Option<String>,
    pub category: String,
    pub state: DownloadState,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub max_connections: u32,
    pub kind: String,
    pub page_url: Option<String>,
    pub page_title: Option<String>,
    pub created_at: i64,
    /// Waiting order: higher starts first, 0 joins the end.
    pub priority: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    /// Why a paused download is paused: null (by the user), "schedule" or "exists".
    pub pause_reason: Option<String>,
    /// This download's own speed limit; null = none.
    pub speed_limit_kbps: Option<u64>,
    /// Torrents only: the info hash, and whether the file list is known yet.
    pub info_hash: Option<String>,
    pub has_meta: Option<bool>,
    /// Saved as MP3 (this download asked for audio).
    pub audio: bool,
}

/// The stored failure text, rewritten in plain language when its code is known.
fn failure_message(r: &DownloadRecord) -> Option<String> {
    let stored = r.error_msg.clone();
    match r.error_kind.as_deref().and_then(ErrorKind::from_code) {
        Some(kind) => Some(user_message(&OdmError::new(
            kind,
            stored.unwrap_or_default(),
        ))),
        None => stored,
    }
}

pub fn to_dto(r: &DownloadRecord, bytes: u64) -> DownloadDto {
    let bytes = match (r.state, r.size) {
        (DownloadState::Completed, Some(size)) => size,
        _ => bytes,
    };
    DownloadDto {
        id: r.id.clone(),
        url: r.url.clone(),
        filename: r.filename.clone(),
        save_dir: r.save_dir.clone(),
        size: r.size,
        bytes,
        mime: r.mime.clone(),
        category: r.category.clone(),
        state: r.state,
        error_code: r.error_kind.clone(),
        error_message: failure_message(r),
        max_connections: r.max_connections,
        kind: r.kind.clone(),
        page_url: r.page_url.clone(),
        page_title: r.page_title.clone(),
        created_at: r.created_at,
        started_at: r.started_at,
        finished_at: r.finished_at,
        pause_reason: r.pause_reason.clone(),
        speed_limit_kbps: r.speed_limit.map(|b| (b / 1024).max(1)),
        priority: r.priority,
        info_hash: r.info_hash.clone(),
        // A torrent gets its size from the file list.
        has_meta: (r.kind == "torrent").then_some(r.size.is_some()),
        audio: odm_engine::convert::wants_mp3(r),
    }
}

/// Chunk views built from stored records, for a download that is not running.
pub fn chunk_views(chunks: &[ChunkRecord]) -> Vec<ChunkView> {
    chunks
        .iter()
        .map(|c| {
            let done = matches!(c.end, Some(e) if c.start + c.written > e);
            ChunkView {
                idx: c.idx,
                start: c.start,
                end: c.end,
                written: c.written,
                state: if done {
                    ChunkViewState::Done
                } else {
                    ChunkViewState::Pending
                },
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DetailDto {
    pub download: DownloadDto,
    pub final_url: Option<String>,
    pub chunks: Vec<ChunkView>,
    /// Names only. Header values (cookies, tokens) never leave the engine.
    pub header_names: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub torrent: Option<TorrentDetailDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TorrentDetailDto {
    pub info_hash: String,
    pub files: Vec<TorrentFileDto>,
    /// Only while the torrent is in the session.
    pub pieces: Option<PieceMapDto>,
    pub trackers: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TorrentFileDto {
    pub idx: usize,
    pub path: String,
    pub size: u64,
    pub done: u64,
    pub selected: bool,
}

/// The bitfield as lowercase hex, most significant bit first.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PieceMapDto {
    pub count: u32,
    pub have_hex: String,
}

/// Everything the UI receives on the `odm://event` channel.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    Upsert {
        download: Box<DownloadDto>,
    },
    Removed {
        id: String,
    },
    ProgressBatch {
        items: Vec<ProgressSnapshot>,
    },
    /// The UI missed events and must reload the list.
    Resync,
    /// A browser download matches a paused or failed one; ask whether to continue it.
    ReuseOffer {
        offer: OfferDto,
    },
    /// A browser download was added paused; ask where to save it and whether to start it.
    ConfirmDownload {
        id: String,
    },
    /// Progress of "Get video tools": `stage` is what is being fetched, `total` 0 if unknown.
    ToolsProgress {
        stage: String,
        done: u64,
        total: u64,
    },
    /// A torrent's file list arrived or changed: reload it.
    TorrentMetadata {
        id: String,
    },
    /// A torrent that is already in the list was added again: show that row.
    Focus {
        id: String,
    },
    /// "When a download finishes: Ask": ask whether to open the file or its folder.
    AskOpen {
        id: String,
    },
    /// A finished download's file name is taken: ask Replace, Keep both or Cancel.
    ExistsPrompt {
        id: String,
        name: String,
    },
    /// Which waiting downloads don't fit on their drives.
    Space {
        report: odm_engine::space::SpaceReport,
    },
    /// Extracting the zip set `key`: bytes written so far, and in total.
    ExtractProgress {
        key: String,
        done: u64,
        total: u64,
    },
    /// The extraction of `key` ended: `folder` is its new folder, `error` what went wrong; it was
    /// cancelled when both are null.
    ExtractDone {
        key: String,
        folder: Option<String>,
        files: u64,
        links_skipped: u64,
        error: Option<String>,
    },
    /// The queue is done: `action` (sleep, shutdown or quit) happens in `seconds` unless the
    /// user cancels or a download starts.
    AfterQueuePending {
        action: AfterQueue,
        seconds: u32,
    },
    /// The countdown was cancelled (by the user, or because a download started).
    AfterQueueCancelled,
    /// The countdown ran out and the action ran (the PC slept and woke, or ODM is quitting).
    AfterQueueDone,
    /// "When the queue is done: Shut down" could not shut the PC down.
    ShutdownFailed {
        message: String,
    },
    /// A newer ODM is published. `notes` is plain text; `date` is RFC 3339, empty if unknown.
    UpdateAvailable {
        version: String,
        notes: String,
        date: String,
    },
    /// The update download: `percent` is null while the size is unknown.
    UpdateProgress {
        percent: Option<u8>,
    },
    /// The update is downloaded and verified; with "Install when I quit ODM" it waits for the quit.
    UpdateReady {
        version: String,
    },
    /// Checking, downloading or installing the update failed; `message` is for the user.
    UpdateFailed {
        message: String,
    },
}

/// The download in `ev`, if this event says it just completed.
pub fn completed_download(ev: &UiEvent) -> Option<&DownloadDto> {
    match ev {
        UiEvent::Upsert { download } if download.state == DownloadState::Completed => {
            Some(download.as_ref())
        }
        _ => None,
    }
}

/// How a download ended, for its notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finished {
    Completed,
    Failed,
}

/// Remembers which downloads have already been reported as completed or failed, so a
/// download that the bridge reports as finished more than once (a fast one is
/// already complete when its earlier events are looked up) notifies only once.
#[derive(Debug, Default)]
pub struct CompletionTracker {
    notified: std::collections::HashMap<String, Finished>,
}

impl CompletionTracker {
    /// The download in `ev` and how it ended, only the first time it is seen completed or
    /// failed. An upsert in any other state, or a removal, forgets the id so a later
    /// ending counts again.
    pub fn newly_finished<'a>(&mut self, ev: &'a UiEvent) -> Option<(&'a DownloadDto, Finished)> {
        match ev {
            UiEvent::Upsert { download } => {
                let how = match download.state {
                    DownloadState::Completed => Finished::Completed,
                    DownloadState::Failed => Finished::Failed,
                    _ => {
                        self.notified.remove(&download.id);
                        return None;
                    }
                };
                let before = self.notified.insert(download.id.clone(), how);
                (before != Some(how)).then_some((download.as_ref(), how))
            }
            UiEvent::Removed { id } => {
                self.notified.remove(id);
                None
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tracker_tests {
    use super::*;

    fn up(id: &str, state: DownloadState) -> UiEvent {
        let mut r = DownloadRecord::new_file(id, "https://e.com/f", "f", "C:/dl");
        r.state = state;
        UiEvent::Upsert {
            download: Box::new(to_dto(&r, 0)),
        }
    }

    #[test]
    fn notifies_once_per_completion() {
        let mut t = CompletionTracker::default();
        let done = up("a", DownloadState::Completed);
        assert_eq!(
            t.newly_finished(&done).map(|(_, f)| f),
            Some(Finished::Completed)
        );
        assert!(t.newly_finished(&done).is_none());
        assert!(t
            .newly_finished(&up("b", DownloadState::Completed))
            .is_some());
    }

    #[test]
    fn removed_or_requeued_allows_another_notification() {
        let mut t = CompletionTracker::default();
        let done = up("a", DownloadState::Completed);
        assert!(t.newly_finished(&done).is_some());
        assert!(t
            .newly_finished(&UiEvent::Removed { id: "a".into() })
            .is_none());
        assert!(t.newly_finished(&done).is_some());
        assert!(t.newly_finished(&up("a", DownloadState::Queued)).is_none());
        assert!(t.newly_finished(&done).is_some());
        assert!(t.newly_finished(&UiEvent::Resync).is_none());
    }

    #[test]
    fn notifies_once_per_failure_then_again_on_completion() {
        let mut t = CompletionTracker::default();
        let failed = up("a", DownloadState::Failed);
        let (d, f) = t.newly_finished(&failed).unwrap();
        assert_eq!((d.id.as_str(), f), ("a", Finished::Failed));
        assert!(t.newly_finished(&failed).is_none());
        // Resumed and finished: a new notification.
        assert!(t
            .newly_finished(&up("a", DownloadState::Downloading))
            .is_none());
        assert_eq!(
            t.newly_finished(&up("a", DownloadState::Completed))
                .map(|(_, f)| f),
            Some(Finished::Completed)
        );
        assert!(t
            .newly_finished(&up("b", DownloadState::Cancelled))
            .is_none());
    }
}

#[cfg(test)]
mod message_tests {
    use super::*;

    fn failed(kind: Option<&str>, msg: &str) -> DownloadRecord {
        let mut r = DownloadRecord::new_file("a", "https://e.com/f", "f", "C:/dl");
        r.state = DownloadState::Failed;
        r.error_kind = kind.map(String::from);
        r.error_msg = Some(msg.into());
        r
    }

    #[test]
    fn a_download_says_whether_it_is_saved_as_mp3() {
        let mut r = DownloadRecord::new_file("a", "https://e.com/f", "f", "C:/dl");
        assert!(!to_dto(&r, 0).audio);
        r.video_override = Some(r#"{"quality":"audio"}"#.into());
        assert!(to_dto(&r, 0).audio);
    }

    #[test]
    fn link_expired_uses_the_spec_text() {
        let dto = to_dto(&failed(Some("link_expired"), "HTTP 403"), 0);
        assert_eq!(
            dto.error_message.as_deref(),
            Some("Link expired — re-send it from the browser.")
        );
        assert_eq!(dto.error_code.as_deref(), Some("link_expired"));
    }

    #[test]
    fn disk_full_is_plain() {
        let dto = to_dto(
            &failed(
                Some("disk_full"),
                "There is not enough space on the disk. (os error 112)",
            ),
            0,
        );
        assert_eq!(dto.error_message.as_deref(), Some("The disk is full."));
    }

    #[test]
    fn unknown_code_keeps_the_stored_message() {
        let dto = to_dto(&failed(Some("weird"), "raw text"), 0);
        assert_eq!(dto.error_message.as_deref(), Some("raw text"));
        let dto = to_dto(&failed(None, "raw text"), 0);
        assert_eq!(dto.error_message.as_deref(), Some("raw text"));
    }
}
