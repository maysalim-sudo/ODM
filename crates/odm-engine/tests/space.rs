//! The queue and the free space on its drives.
use odm_core::DownloadState;
use odm_engine::space::{Disks, Drive, RESERVE};
use odm_engine::{AddRequest, EngineConfig, EngineEvent, ManagerHandle};
use odm_store::Store;
use odm_testserver::{Faults, TestServer};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MB: u64 = 1 << 20;

/// One drive per top folder name ("c", "d"); `free` is what drive "c" has beyond the reserve.
struct FakeDisks {
    root: std::path::PathBuf,
    free: AtomicU64,
    slow: bool,
}

impl FakeDisks {
    fn new(root: &Path, free: u64) -> Arc<Self> {
        Arc::new(Self {
            root: root.to_path_buf(),
            free: AtomicU64::new(free),
            slow: false,
        })
    }
}

impl Disks for FakeDisks {
    fn drive_of(&self, dir: &Path) -> Option<Drive> {
        if self.slow {
            std::thread::sleep(Duration::from_secs(5));
        }
        let key = dir
            .strip_prefix(&self.root)
            .ok()?
            .components()
            .next()?
            .as_os_str()
            .to_string_lossy()
            .into_owned();
        let free = match key.as_str() {
            "c" => self.free.load(Ordering::SeqCst),
            _ => 100 * MB,
        };
        Some(Drive {
            label: format!("{}:", key.to_uppercase()),
            key,
            free: free + RESERVE,
        })
    }
}

fn cfg(root: &Path) -> EngineConfig {
    EngineConfig {
        download_dir: root.join("c"),
        sort_by_type: false,
        progress_interval: Duration::from_millis(50),
        persist_interval: Duration::from_millis(100),
        timer_interval: Duration::from_millis(50),
        proxy: odm_engine::config::ProxyConfig::Direct,
        ..EngineConfig::default()
    }
}

async fn start(root: &Path, disks: Arc<FakeDisks>) -> ManagerHandle {
    ManagerHandle::start_with_disks(cfg(root), Store::open_in_memory().unwrap(), disks)
        .await
        .unwrap()
}

fn sized(url: String, size: u64) -> AddRequest {
    AddRequest {
        size_hint: Some(size),
        ..AddRequest::new(url)
    }
}

async fn state(m: &ManagerHandle, id: &str) -> DownloadState {
    m.store().get_download(id).await.unwrap().unwrap().state
}

async fn wait_for(m: &ManagerHandle, id: &str, want: DownloadState) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while state(m, id).await != want {
        assert!(
            Instant::now() < deadline,
            "waiting for {want:?}, is {:?}",
            state(m, id).await
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Long enough for several timer passes to do something wrong.
async fn a_few_ticks() {
    tokio::time::sleep(Duration::from_millis(400)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_that_does_not_fit_waits_and_starts_once_there_is_room() {
    let d = tempfile::tempdir().unwrap();
    let s = TestServer::start(2 * MB, Faults::default()).await;
    let disks = FakeDisks::new(d.path(), MB);
    let m = start(d.path(), disks.clone()).await;
    let mut rx = m.subscribe();
    let id = m.add(sized(s.url("/file"), 2 * MB)).await.unwrap();
    a_few_ticks().await;
    assert_eq!(state(&m, &id).await, DownloadState::Queued);
    let r = m.space().await.unwrap();
    assert_eq!(r.held, std::slice::from_ref(&id));
    assert_eq!(
        (r.drives[0].label.as_str(), r.drives[0].missing),
        ("C:", MB)
    );
    // One event for the change, not one for every pass.
    let mut events = 0;
    while let Ok(e) = rx.try_recv() {
        if let EngineEvent::Space { report } = e {
            assert_eq!(report.held, std::slice::from_ref(&id));
            events += 1;
        }
    }
    assert_eq!(events, 1);

    disks.free.store(50 * MB, Ordering::SeqCst);
    wait_for(&m, &id, DownloadState::Completed).await;
    assert_eq!(m.space().await.unwrap(), Default::default());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_next_one_that_fits_starts_and_the_queue_is_not_done() {
    let d = tempfile::tempdir().unwrap();
    let s = TestServer::start(MB, Faults::default()).await;
    let m = start(d.path(), FakeDisks::new(d.path(), 2 * MB)).await;
    let mut rx = m.subscribe();
    let big = m.add(sized(s.url("/file"), 9 * MB)).await.unwrap();
    let small = m.add(sized(s.url("/file"), MB)).await.unwrap();
    wait_for(&m, &small, DownloadState::Completed).await;
    a_few_ticks().await;
    assert_eq!(state(&m, &big).await, DownloadState::Queued);
    while let Ok(e) = rx.try_recv() {
        assert!(!matches!(e, EngineEvent::QueueDone), "one is still held");
    }
    // Taking the held one off the list clears the report.
    m.remove(&big, false).await.unwrap();
    a_few_ticks().await;
    assert_eq!(m.space().await.unwrap(), Default::default());
}

#[tokio::test(flavor = "multi_thread")]
async fn start_now_does_not_skip_the_check() {
    let d = tempfile::tempdir().unwrap();
    let s = TestServer::start(2 * MB, Faults::default()).await;
    let m = start(d.path(), FakeDisks::new(d.path(), MB)).await;
    let id = m
        .add(AddRequest {
            start_now: true,
            ..sized(s.url("/file"), 2 * MB)
        })
        .await
        .unwrap();
    m.resume(&id).await.unwrap();
    a_few_ticks().await;
    assert_eq!(state(&m, &id).await, DownloadState::Queued);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_drive_that_does_not_answer_does_not_stop_the_queue() {
    let d = tempfile::tempdir().unwrap();
    let s = TestServer::start(MB, Faults::default()).await;
    let disks = Arc::new(FakeDisks {
        root: d.path().to_path_buf(),
        free: AtomicU64::new(0),
        slow: true,
    });
    let m = start(d.path(), disks).await;
    let id = m.add(sized(s.url("/file"), MB)).await.unwrap();
    let t = Instant::now();
    wait_for(&m, &id, DownloadState::Completed).await;
    assert!(t.elapsed() < Duration::from_secs(4), "{:?}", t.elapsed());
}

#[tokio::test(flavor = "multi_thread")]
async fn held_again_after_a_restart() {
    let d = tempfile::tempdir().unwrap();
    let s = TestServer::start(2 * MB, Faults::default()).await;
    let store = Store::open_in_memory().unwrap();
    let disks = FakeDisks::new(d.path(), MB);
    let m = ManagerHandle::start_with_disks(cfg(d.path()), store.clone(), disks.clone())
        .await
        .unwrap();
    let id = m.add(sized(s.url("/file"), 2 * MB)).await.unwrap();
    m.shutdown().await;
    let m = ManagerHandle::start_with_disks(cfg(d.path()), store, disks)
        .await
        .unwrap();
    a_few_ticks().await;
    assert_eq!(m.space().await.unwrap().held, [id]);
}

#[tokio::test(flavor = "multi_thread")]
async fn pausing_a_held_one_clears_the_report_at_once() {
    let d = tempfile::tempdir().unwrap();
    let s = TestServer::start(2 * MB, Faults::default()).await;
    let config = EngineConfig {
        timer_interval: Duration::from_secs(60),
        ..cfg(d.path())
    };
    let disks = FakeDisks::new(d.path(), MB);
    let m = ManagerHandle::start_with_disks(config, Store::open_in_memory().unwrap(), disks)
        .await
        .unwrap();
    let id = m.add(sized(s.url("/file"), 2 * MB)).await.unwrap();
    assert_eq!(m.space().await.unwrap().held, std::slice::from_ref(&id));
    m.pause(&id).await.unwrap();
    assert_eq!(m.space().await.unwrap(), Default::default());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_size_learned_late_goes_back_to_waiting_without_looping() {
    let d = tempfile::tempdir().unwrap();
    let s = TestServer::start(2 * MB, Faults::default()).await;
    let disks = FakeDisks::new(d.path(), MB);
    let m = start(d.path(), disks.clone()).await;
    // No size: it starts, asks the server and learns it doesn't fit.
    let id = m.add(AddRequest::new(s.url("/file"))).await.unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while m.space().await.unwrap().held.is_empty() {
        assert!(Instant::now() < deadline, "never held");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let asked = s.requests.load(Ordering::SeqCst);
    a_few_ticks().await;
    assert_eq!(state(&m, &id).await, DownloadState::Queued);
    assert_eq!(
        s.requests.load(Ordering::SeqCst),
        asked,
        "it keeps retrying"
    );
    let c = d.path().join("c");
    assert!(!c.exists() || std::fs::read_dir(c).unwrap().next().is_none());

    disks.free.store(50 * MB, Ordering::SeqCst);
    wait_for(&m, &id, DownloadState::Completed).await;
}

/// Three held on "c": one partly downloaded before, two not started.
async fn three_waiting(m: &ManagerHandle, s: &TestServer) -> Vec<String> {
    let mut ids = Vec::new();
    for _ in 0..3 {
        ids.push(m.add(sized(s.url("/file"), 2 * MB)).await.unwrap());
    }
    let chunk = odm_store::ChunkRecord {
        idx: 0,
        start: 0,
        end: Some(2 * MB - 1),
        written: 10,
    };
    m.store()
        .replace_chunks(&ids[0], vec![chunk])
        .await
        .unwrap();
    ids
}

async fn dir_of(m: &ManagerHandle, id: &str) -> std::path::PathBuf {
    let r = m.store().get_download(id).await.unwrap().unwrap();
    r.save_dir.into()
}

#[tokio::test(flavor = "multi_thread")]
async fn moves_only_what_has_not_started() {
    let d = tempfile::tempdir().unwrap();
    let s = TestServer::start(2 * MB, Faults::default()).await;
    let m = start(d.path(), FakeDisks::new(d.path(), 1)).await;
    let ids = three_waiting(&m, &s).await;
    let to = d.path().join("d").join("zips");
    let moved = m.move_waiting("c".into(), to.clone()).await.unwrap();
    assert_eq!((moved.moved, moved.stayed), (2, 1));
    assert_eq!(dir_of(&m, &ids[0]).await, d.path().join("c"));
    for id in &ids[1..] {
        wait_for(&m, id, DownloadState::Completed).await;
        assert_eq!(dir_of(&m, id).await, to);
    }
    assert_eq!(m.space().await.unwrap().held, [ids[0].clone()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_target_that_does_not_help_changes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let s = TestServer::start(2 * MB, Faults::default()).await;
    let m = start(d.path(), FakeDisks::new(d.path(), 1)).await;
    let ids = three_waiting(&m, &s).await;
    let same = m
        .move_waiting("c".into(), d.path().join("c").join("other"))
        .await
        .unwrap_err();
    assert_eq!(
        same.message,
        "That folder is on the same drive. Choose another drive."
    );
    // "d" has 100 MB; a third download takes most of the need beyond it.
    let big = m.add(sized(s.url("/file"), 500 * MB)).await.unwrap();
    let full = m
        .move_waiting("c".into(), d.path().join("d"))
        .await
        .unwrap_err();
    assert!(
        full.message.starts_with("That drive is too full as well: ")
            && full.message.ends_with(" free."),
        "{}",
        full.message
    );
    for id in ids.iter().chain([&big]) {
        assert_eq!(dir_of(&m, id).await, d.path().join("c"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reservation_holds_a_download_until_it_is_released() {
    let d = tempfile::tempdir().unwrap();
    let s = TestServer::start(2 * MB, Faults::default()).await;
    let m = start(d.path(), FakeDisks::new(d.path(), 3 * MB)).await;
    let c = d.path().join("c");
    m.reserve(Some((c.clone(), 2 * MB))).await.unwrap();
    let id = m.add(sized(s.url("/file"), 2 * MB)).await.unwrap();
    a_few_ticks().await;
    assert_eq!(state(&m, &id).await, DownloadState::Queued);
    assert_eq!(m.space().await.unwrap().held, std::slice::from_ref(&id));
    m.reserve(None).await.unwrap();
    wait_for(&m, &id, DownloadState::Completed).await;
}
