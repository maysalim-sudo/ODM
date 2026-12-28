use odm_core::DownloadState;
use odm_engine::download::part_path;
use odm_engine::{AddRequest, EngineConfig, ManagerHandle};
use odm_store::Store;
use odm_testserver::{body, Faults, TestServer};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::{Duration, Instant};

const MB: u64 = 1 << 20;

fn cfg(dir: &Path) -> EngineConfig {
    EngineConfig {
        download_dir: dir.to_path_buf(),
        persist_interval: Duration::from_millis(200),
        // Hermetic behind a system proxy: the test servers are on this PC.
        proxy: odm_engine::config::ProxyConfig::Direct,
        ..Default::default()
    }
}

/// Regression: the old engine deadlocked when controllers + chunks exceeded the pool.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_downloads_many_connections_no_deadlock() {
    let d = tempfile::tempdir().unwrap();
    let s = TestServer::start(
        8 * MB,
        Faults {
            bytes_per_sec: Some(MB),
            ..Default::default()
        },
    )
    .await;
    let mut c = cfg(d.path());
    c.max_concurrent = 10;
    c.max_connections = 32;
    let m = ManagerHandle::start(c, Store::open_in_memory().unwrap())
        .await
        .unwrap();
    let mut ids = Vec::new();
    for _ in 0..32 {
        ids.push(m.add(AddRequest::new(s.url("/file"))).await.unwrap());
    }
    let res = tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            let all = m.store().list_downloads().await.unwrap();
            if all.iter().all(|r| r.state == DownloadState::Completed) {
                break all;
            }
            assert!(
                all.iter().all(|r| r.state != DownloadState::Failed),
                "a download failed"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("deadlock: downloads did not finish in 120 s");
    let want = Sha256::digest(body(8 * MB)).to_vec();
    for r in res {
        let got = Sha256::digest(std::fs::read(Path::new(&r.save_dir).join(&r.filename)).unwrap())
            .to_vec();
        assert_eq!(got, want, "{}", r.filename);
    }
    let peak = s.max_concurrent();
    println!("observed peak concurrent connections: {peak}");
    assert!(
        peak > 32,
        "downloads did not overlap enough: peak {peak} connections (need > 32, the old pool size)"
    );
    m.shutdown().await;
}

/// Regression: kill the process mid-download (no graceful persist), restart, compare hashes.
#[test]
fn crash_mid_download_then_resume_is_identical() {
    let d = tempfile::tempdir().unwrap();
    let db = d.path().join("odm.db");
    let store = Store::open(&db).unwrap();

    // Server lives in its own runtime so it survives the "crash".
    let server_rt = tokio::runtime::Runtime::new().unwrap();
    let s = server_rt.block_on(TestServer::start(
        8 * MB,
        Faults {
            bytes_per_sec: Some(MB),
            ..Default::default()
        },
    ));
    let url = s.url("/file");

    // Runtime 1: start downloading, then drop it abruptly.
    let rt1 = tokio::runtime::Runtime::new().unwrap();
    let id = rt1.block_on(async {
        let m = ManagerHandle::start(cfg(d.path()), store.clone())
            .await
            .unwrap();
        let id = m.add(AddRequest::new(url.clone())).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let w: u64 = store
                .get_chunks(&id)
                .await
                .unwrap()
                .iter()
                .map(|c| c.written)
                .sum();
            if w > MB {
                break;
            }
            assert!(Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        id
    });
    rt1.shutdown_background(); // abrupt: no final persist, no state change

    // Runtime 2: fresh manager over the same DB must finish with identical bytes.
    let rt2 = tokio::runtime::Runtime::new().unwrap();
    rt2.block_on(async {
        let m = ManagerHandle::start(cfg(d.path()), store.clone())
            .await
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        let r = loop {
            let r = store.get_download(&id).await.unwrap().unwrap();
            if r.state == DownloadState::Completed {
                break r;
            }
            assert!(r.state != DownloadState::Failed, "{:?}", r.error_msg);
            assert!(Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        let got = Sha256::digest(std::fs::read(Path::new(&r.save_dir).join(&r.filename)).unwrap())
            .to_vec();
        assert_eq!(got, Sha256::digest(body(8 * MB)).to_vec());
        m.shutdown().await;
    });
    drop(s);
}

/// Regression: the old allocator produced a 1-byte file.
#[tokio::test(flavor = "multi_thread")]
async fn part_file_is_preallocated_to_full_size() {
    let d = tempfile::tempdir().unwrap();
    let s = TestServer::start(
        8 * MB,
        Faults {
            bytes_per_sec: Some(MB),
            ..Default::default()
        },
    )
    .await;
    let m = ManagerHandle::start(cfg(d.path()), Store::open_in_memory().unwrap())
        .await
        .unwrap();
    let id = m.add(AddRequest::new(s.url("/file"))).await.unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let r = m.store().get_download(&id).await.unwrap().unwrap();
        if r.state == DownloadState::Downloading {
            let part = part_path(&r);
            if let Ok(meta) = std::fs::metadata(&part) {
                assert_eq!(meta.len(), 8 * MB);
                break;
            }
        }
        assert!(Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    m.cancel(&id, true).await.unwrap();
}

mod sign_in_page {
    //! A login that expired answers `200` with a web page. On 2026-12-28 ODM saved Google's
    //! sign-in page into 13 zips and counted it as progress.
    use odm_core::{DownloadState, ErrorKind};
    use odm_engine::{AddRequest, EngineConfig, ManagerHandle};
    use odm_store::{DownloadRecord, Store};
    use odm_testserver::{body, Faults, TestServer, SIGN_IN_PAGE};
    use std::time::{Duration, Instant};

    const MB: u64 = 1 << 20;

    async fn manager(dir: &std::path::Path) -> ManagerHandle {
        let cfg = EngineConfig {
            download_dir: dir.to_path_buf(),
            sort_by_type: false,
            persist_interval: Duration::from_millis(50),
            proxy: odm_engine::config::ProxyConfig::Direct,
            ..EngineConfig::default()
        };
        ManagerHandle::start(cfg, Store::open_in_memory().unwrap())
            .await
            .unwrap()
    }

    async fn ended(m: &ManagerHandle, id: &str) -> DownloadRecord {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let r = m.store().get_download(id).await.unwrap().unwrap();
            if matches!(r.state, DownloadState::Completed | DownloadState::Failed) {
                return r;
            }
            assert!(Instant::now() < deadline, "still {:?}", r.state);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn named(url: String, name: &str) -> AddRequest {
        AddRequest {
            filename: Some(name.into()),
            ..AddRequest::new(url)
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn is_never_saved_as_the_file() {
        let d = tempfile::tempdir().unwrap();
        let s = TestServer::start(
            2 * MB,
            Faults {
                sign_in_after: Some(0),
                ..Default::default()
            },
        )
        .await;
        let m = manager(d.path()).await;
        let mut req = named(s.url("/file"), "photos-001.zip");
        req.size_hint = Some(2 * MB);
        let id = m.add(req).await.unwrap();
        let r = ended(&m, &id).await;
        assert_eq!(r.state, DownloadState::Failed);
        assert_eq!(r.error_kind.as_deref(), Some("link_expired"));
        assert_eq!(r.size, Some(2 * MB), "the real size is kept");
        assert!(m.store().get_chunks(&id).await.unwrap().is_empty());
        let files = std::fs::read_dir(d.path()).unwrap().count();
        assert_eq!(files, 0, "nothing on disk");
        // Told apart from a broken connection: no retries.
        assert_eq!(ErrorKind::LinkExpired.code(), "link_expired");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn in_the_middle_keeps_what_was_downloaded() {
        let d = tempfile::tempdir().unwrap();
        // The probe and the first request work; that one breaks off, and the login is gone.
        let s = TestServer::start(
            2 * MB,
            Faults {
                drop_after: Some(MB),
                drop_times: 2,
                sign_in_after: Some(2),
                ..Default::default()
            },
        )
        .await;
        let m = manager(d.path()).await;
        let mut req = named(s.url("/file"), "photos-001.zip");
        req.max_connections = Some(1);
        let id = m.add(req).await.unwrap();
        let r = ended(&m, &id).await;
        assert_eq!(r.error_kind.as_deref(), Some("link_expired"));
        let written: u64 = m
            .store()
            .get_chunks(&id)
            .await
            .unwrap()
            .iter()
            .map(|c| c.written)
            .sum();
        assert_eq!(written, MB);
        let part = std::fs::read_dir(d.path()).unwrap().next().unwrap();
        let bytes = std::fs::read(part.unwrap().path()).unwrap();
        assert_eq!(bytes[..MB as usize], body(2 * MB)[..MB as usize]);

        // A fresh link carries on from there.
        let good = TestServer::start(2 * MB, Faults::default()).await;
        m.refresh_url(&id, good.url("/file"), None).await.unwrap();
        m.resume(&id).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while m.store().get_download(&id).await.unwrap().unwrap().state != DownloadState::Completed
        {
            assert!(Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(
            std::fs::read(d.path().join("photos-001.zip")).unwrap(),
            body(2 * MB)
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_page_asked_for_still_downloads() {
        let d = tempfile::tempdir().unwrap();
        let s = TestServer::start(
            MB,
            Faults {
                sign_in_after: Some(0),
                ..Default::default()
            },
        )
        .await;
        let m = manager(d.path()).await;
        for name in ["article.html", "article", "get.php"] {
            let id = m.add(named(s.url("/file"), name)).await.unwrap();
            assert_eq!(
                ended(&m, &id).await.state,
                DownloadState::Completed,
                "{name}"
            );
            assert_eq!(
                std::fs::read_to_string(d.path().join(name)).unwrap(),
                SIGN_IN_PAGE
            );
        }
    }
}
