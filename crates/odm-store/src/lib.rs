//! SQLite persistence. One dedicated thread owns the connection; callers
//! submit closures over a channel and await the result.
mod migrations;
mod models;
mod repo;

pub use models::{
    now_ms, ChunkRecord, DownloadRecord, HlsMeta, ProbeMeta, SegmentRecord, TorrentFileRecord,
    TorrentMetaRecord,
};

use odm_core::DownloadState;
use rusqlite::Connection;
use std::path::Path;
use std::sync::mpsc;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("sqlite: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("store thread closed")]
    Closed,
    #[error("database schema {found} is newer than this app supports ({supported})")]
    NewerSchema { found: i64, supported: i64 },
}

type Job = Box<dyn FnOnce(&mut Connection) + Send>;

#[derive(Clone)]
pub struct Store {
    tx: mpsc::Sender<Job>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        Self::start(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::start(Connection::open_in_memory()?)
    }

    fn start(mut conn: Connection) -> Result<Self, StoreError> {
        // In-memory DBs answer "memory" to the WAL pragma; that's fine.
        let _: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        migrations::migrate(&mut conn)?;
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("odm-store".into())
            .spawn(move || {
                for job in rx {
                    job(&mut conn);
                }
            })
            .expect("spawn store thread");
        Ok(Self { tx })
    }

    pub async fn call<R, F>(&self, f: F) -> Result<R, StoreError>
    where
        R: Send + 'static,
        F: FnOnce(&mut Connection) -> rusqlite::Result<R> + Send + 'static,
    {
        let (otx, orx) = tokio::sync::oneshot::channel();
        self.tx
            .send(Box::new(move |c| {
                let _ = otx.send(f(c));
            }))
            .map_err(|_| StoreError::Closed)?;
        Ok(orx.await.map_err(|_| StoreError::Closed)??)
    }

    pub async fn insert_download(&self, d: DownloadRecord) -> Result<(), StoreError> {
        self.call(move |c| repo::insert_download(c, &d)).await
    }
    pub async fn get_download(&self, id: &str) -> Result<Option<DownloadRecord>, StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::get_download(c, &id)).await
    }
    pub async fn list_downloads(&self) -> Result<Vec<DownloadRecord>, StoreError> {
        self.call(|c| repo::list_downloads(c)).await
    }
    pub async fn list_by_state(&self, s: DownloadState) -> Result<Vec<DownloadRecord>, StoreError> {
        self.call(move |c| repo::list_by_state(c, s)).await
    }
    pub async fn set_state(
        &self,
        id: &str,
        s: DownloadState,
        err: Option<(String, String)>,
    ) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::set_state(c, &id, s, err)).await
    }
    pub async fn update_probe(&self, id: &str, m: ProbeMeta) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::update_probe(c, &id, &m)).await
    }
    pub async fn set_filename(&self, id: &str, name: String) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::set_filename(c, &id, &name)).await
    }
    pub async fn set_headers(&self, id: &str, h: Vec<(String, String)>) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::set_headers(c, &id, &h)).await
    }
    pub async fn get_headers(&self, id: &str) -> Result<Vec<(String, String)>, StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::get_headers(c, &id)).await
    }
    pub async fn replace_chunks(&self, id: &str, ch: Vec<ChunkRecord>) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::replace_chunks(c, &id, &ch)).await
    }
    pub async fn save_progress(&self, id: &str, p: Vec<(u32, u64)>) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::save_progress(c, &id, &p)).await
    }
    pub async fn get_chunks(&self, id: &str) -> Result<Vec<ChunkRecord>, StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::get_chunks(c, &id)).await
    }
    pub async fn delete_download(&self, id: &str) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::delete_download(c, &id)).await
    }
    pub async fn reset_interrupted(&self) -> Result<usize, StoreError> {
        self.call(|c| repo::reset_interrupted(c)).await
    }
    pub async fn insert_download_with_headers(
        &self,
        d: DownloadRecord,
        h: Vec<(String, String)>,
    ) -> Result<(), StoreError> {
        self.call(move |c| repo::insert_download_with_headers(c, &d, &h))
            .await
    }
    pub async fn list_with_bytes(&self) -> Result<Vec<(DownloadRecord, u64)>, StoreError> {
        self.call(|c| repo::list_with_bytes(c)).await
    }
    pub async fn get_with_bytes(
        &self,
        id: &str,
    ) -> Result<Option<(DownloadRecord, u64)>, StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::get_with_bytes(c, &id)).await
    }
    pub async fn count_by_state(&self) -> Result<Vec<(DownloadState, u64)>, StoreError> {
        self.call(|c| repo::count_by_state(c)).await
    }
    pub async fn set_url(&self, id: &str, url: String) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::set_url(c, &id, &url)).await
    }
    pub async fn set_placement(
        &self,
        id: &str,
        category: String,
        save_dir: String,
    ) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::set_placement(c, &id, &category, &save_dir))
            .await
    }
    pub async fn set_target(
        &self,
        id: &str,
        filename: Option<String>,
        save_dir: Option<String>,
    ) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::set_target(c, &id, filename.as_deref(), save_dir.as_deref()))
            .await
    }
    pub async fn replace_segments(
        &self,
        id: &str,
        s: Vec<SegmentRecord>,
    ) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::replace_segments(c, &id, &s)).await
    }
    pub async fn get_segments(&self, id: &str) -> Result<Vec<SegmentRecord>, StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::get_segments(c, &id)).await
    }
    pub async fn mark_segment_done(
        &self,
        id: &str,
        idx: u32,
        bytes: u64,
    ) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::mark_segment_done(c, &id, idx, bytes))
            .await
    }
    pub async fn set_hls_meta(&self, id: &str, m: HlsMeta) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::set_hls_meta(c, &id, &m)).await
    }
    pub async fn get_hls_meta(&self, id: &str) -> Result<Option<HlsMeta>, StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::get_hls_meta(c, &id)).await
    }
    /// Pauses with a reason (`None` = by the user); any later `set_state` clears it.
    pub async fn set_paused(&self, id: &str, reason: Option<String>) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::set_paused(c, &id, reason.as_deref()))
            .await
    }
    /// Deletes the records (never the files) of downloads completed before `cutoff_ms`.
    /// `keep`: ids left alone whatever their age.
    pub async fn delete_completed_before(
        &self,
        cutoff_ms: i64,
        keep: Vec<String>,
    ) -> Result<Vec<String>, StoreError> {
        self.call(move |c| repo::delete_completed_before(c, cutoff_ms, &keep))
            .await
    }
    /// A download's own speed limit in bytes per second; None = none.
    pub async fn reorder_queue(&self, ids: Vec<String>) -> Result<Vec<String>, StoreError> {
        self.call(move |c| repo::reorder_queue(c, &ids)).await
    }
    pub async fn set_speed_limit(&self, id: &str, bps: Option<u64>) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::set_speed_limit(c, &id, bps)).await
    }
    pub async fn find_by_info_hash(
        &self,
        hash: &str,
    ) -> Result<Option<DownloadRecord>, StoreError> {
        let hash = hash.to_string();
        self.call(move |c| repo::find_by_info_hash(c, &hash)).await
    }
    pub async fn put_torrent_meta(&self, m: TorrentMetaRecord) -> Result<(), StoreError> {
        self.call(move |c| repo::put_torrent_meta(c, &m)).await
    }
    pub async fn get_torrent_meta(
        &self,
        id: &str,
    ) -> Result<Option<TorrentMetaRecord>, StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::get_torrent_meta(c, &id)).await
    }
    pub async fn merge_trackers(
        &self,
        id: &str,
        add: Vec<String>,
    ) -> Result<Vec<String>, StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::merge_trackers(c, &id, &add)).await
    }
    pub async fn replace_torrent_files(
        &self,
        id: &str,
        files: Vec<TorrentFileRecord>,
    ) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::replace_torrent_files(c, &id, &files))
            .await
    }
    pub async fn get_torrent_files(&self, id: &str) -> Result<Vec<TorrentFileRecord>, StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::get_torrent_files(c, &id)).await
    }
    pub async fn set_torrent_selection(
        &self,
        id: &str,
        selected: Vec<usize>,
    ) -> Result<u64, StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::set_torrent_selection(c, &id, &selected))
            .await
    }
    pub async fn save_torrent_progress(
        &self,
        id: &str,
        done: Vec<(usize, u64)>,
    ) -> Result<(), StoreError> {
        let id = id.to_string();
        self.call(move |c| repo::save_torrent_progress(c, &id, &done))
            .await
    }
}
