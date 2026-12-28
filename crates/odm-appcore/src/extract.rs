//! Extracts the zips of one set into one new folder.
//!
//! Everything goes to a hidden temporary folder first, which is renamed at the end, so nothing
//! that looks complete is left behind by a cancel, an error or a crash. A marker file names the
//! temporary folder for [`clean_leftover`] at the next start.
use odm_core::filename::{sanitize, unique_name};
use std::collections::HashMap;
use std::io::{ErrorKind as Io, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tokio_util::sync::CancellationToken;
use zip::read::ZipFile;
use zip::result::ZipError;
use zip::{ExtraField, ZipArchive};

const TEMP_PREFIX: &str = ".odm-extract-";
/// How much is written between two looks at the cancel button.
const STEP: usize = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Inspection {
    pub files: u64,
    /// Unpacked size.
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Extracted {
    pub dir: PathBuf,
    pub files: u64,
    pub bytes: u64,
    /// Links inside the zips are never created.
    pub links_skipped: u64,
}

#[derive(Debug, PartialEq)]
pub enum ExtractError {
    Cancelled,
    Message(String),
}

fn message(m: impl Into<String>) -> ExtractError {
    ExtractError::Message(m.into())
}

fn name_of(zip: &Path) -> String {
    zip.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn damaged(zip: &Path) -> ExtractError {
    message(format!("{} is damaged. Download it again.", name_of(zip)))
}

/// A disk problem, in words.
fn disk(e: std::io::Error) -> ExtractError {
    match e.kind() {
        Io::StorageFull => message("The drive is full."),
        _ => message(format!("The files couldn't be written: {e}")),
    }
}

fn unreadable(zip: &Path, e: ZipError) -> ExtractError {
    match e {
        ZipError::Io(e) if e.kind() == Io::NotFound => {
            message(format!("{} isn't in its folder any more.", name_of(zip)))
        }
        ZipError::Io(e) if !broken(&e) => message(format!("{} can't be read: {e}", name_of(zip))),
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) | ZipError::InvalidPassword => {
            message(format!(
                "{} is protected with a password. ODM can't extract it.",
                name_of(zip)
            ))
        }
        ZipError::UnsupportedArchive(_) => message(format!(
            "{} is packed in a way ODM can't extract.",
            name_of(zip)
        )),
        _ => damaged(zip),
    }
}

/// The zip's content is wrong, as opposed to a disk that can't be read.
fn broken(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        Io::InvalidData | Io::InvalidInput | Io::UnexpectedEof | Io::Other
    )
}

type Archive = ZipArchive<std::io::BufReader<std::fs::File>>;

fn open(zip: &Path) -> Result<Archive, ExtractError> {
    let file = std::fs::File::open(zip).map_err(|e| unreadable(zip, e.into()))?;
    ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| unreadable(zip, e))
}

/// Reads the zips' tables of contents: how many files, and how much space they need.
pub fn inspect(zips: &[PathBuf]) -> Result<Inspection, ExtractError> {
    let mut out = Inspection { files: 0, bytes: 0 };
    for zip in zips {
        let mut archive = open(zip)?;
        for i in 0..archive.len() {
            let entry = archive.by_index(i).map_err(|e| unreadable(zip, e))?;
            if !entry.is_dir() && !entry.is_symlink() {
                out.files += 1;
                out.bytes = out.bytes.saturating_add(entry.size());
            }
        }
    }
    Ok(out)
}

/// The entry's path as safe folder and file names, or `None` when it points outside the folder.
fn parts_of(name: &str) -> Option<Vec<String>> {
    let absolute = name.starts_with(['/', '\\']) || name.as_bytes().get(1) == Some(&b':');
    let parts: Vec<&str> = name
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if absolute || parts.is_empty() || parts.contains(&"..") {
        return None;
    }
    Some(parts.into_iter().map(sanitize).collect())
}

/// When the file was last changed. The extra field is exact; the plain date is local time.
fn modified(entry: &ZipFile) -> Option<SystemTime> {
    let exact = entry.extra_data_fields().find_map(|f| match f {
        ExtraField::ExtendedTimestamp(t) => t.mod_time(),
        _ => None,
    });
    if let Some(s) = exact {
        return Some(SystemTime::UNIX_EPOCH + Duration::from_secs(s.into()));
    }
    use chrono::TimeZone;
    let d = entry.last_modified()?;
    chrono::Local
        .with_ymd_and_hms(
            d.year().into(),
            d.month().into(),
            d.day().into(),
            d.hour().into(),
            d.minute().into(),
            d.second().into(),
        )
        .earliest()
        .map(SystemTime::from)
}

/// Extracts `zips` into one new folder in `parent`, called `name` or, when that is taken,
/// `name (1)`. Every file's checksum is verified. On an error or a cancel nothing is left.
pub fn extract(
    zips: &[PathBuf],
    parent: &Path,
    name: &str,
    marker: &Path,
    cancel: &CancellationToken,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<Extracted, ExtractError> {
    let total = inspect(zips)?.bytes;
    let temp = parent.join(format!("{TEMP_PREFIX}{}", uuid::Uuid::new_v4().simple()));
    let note = serde_json::json!({ "dir": temp }).to_string();
    std::fs::write(marker, note).map_err(disk)?;
    let made = std::fs::create_dir_all(&temp).map_err(disk);
    hide(&temp, true);
    let result = made
        .and_then(|()| fill(zips, &temp, total, cancel, on_progress))
        .and_then(|mut done| {
            hide(&temp, false);
            done.dir = parent.join(unique_name(&sanitize(name), |n| parent.join(n).exists()));
            std::fs::rename(&temp, &done.dir).map_err(disk)?;
            Ok(done)
        });
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&temp);
    }
    if !temp.exists() {
        let _ = std::fs::remove_file(marker);
    }
    result
}

fn fill(
    zips: &[PathBuf],
    temp: &Path,
    total: u64,
    cancel: &CancellationToken,
    on_progress: &mut dyn FnMut(u64, u64),
) -> Result<Extracted, ExtractError> {
    let mut out = Extracted {
        dir: temp.to_path_buf(),
        files: 0,
        bytes: 0,
        links_skipped: 0,
    };
    // Paths written so far, in lower case as Windows compares them, with checksum and size.
    let mut written: HashMap<String, (u32, u64)> = HashMap::new();
    let mut seen = 0u64;
    let mut buf = vec![0u8; STEP];
    for zip in zips {
        let mut archive = open(zip)?;
        for i in 0..archive.len() {
            if cancel.is_cancelled() {
                return Err(ExtractError::Cancelled);
            }
            let mut entry = archive.by_index(i).map_err(|e| unreadable(zip, e))?;
            let mut parts = parts_of(entry.name()).ok_or_else(|| {
                message(format!(
                    "{} holds a file that would land outside the folder, so it wasn't extracted.",
                    name_of(zip)
                ))
            })?;
            if entry.is_symlink() {
                out.links_skipped += 1;
                continue;
            }
            if entry.is_dir() {
                std::fs::create_dir_all(temp.join(parts.iter().collect::<PathBuf>()))
                    .map_err(disk)?;
                continue;
            }
            let file = parts.pop().unwrap_or_default();
            let folder: PathBuf = parts.iter().collect();
            let key = |n: &str| folder.join(n).to_string_lossy().to_lowercase();
            let id = (entry.crc32(), entry.size());
            if written.get(&key(&file)) == Some(&id) {
                seen += entry.size();
                on_progress(seen, total);
                continue;
            }
            let file = unique_name(&file, |n| written.contains_key(&key(n)));
            written.insert(key(&file), id);
            let dir = temp.join(&folder);
            std::fs::create_dir_all(&dir).map_err(disk)?;
            let mut target = std::fs::File::create(dir.join(&file)).map_err(disk)?;
            loop {
                if cancel.is_cancelled() {
                    return Err(ExtractError::Cancelled);
                }
                // Reading to the end is what verifies the checksum.
                let n = match entry.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(e) if e.kind() == Io::Interrupted => continue,
                    Err(e) => return Err(unreadable(zip, e.into())),
                };
                target.write_all(&buf[..n]).map_err(disk)?;
                seen += n as u64;
                out.bytes += n as u64;
                on_progress(seen, total);
            }
            if let Some(t) = modified(&entry) {
                let _ = target.set_modified(t);
            }
            out.files += 1;
        }
    }
    Ok(out)
}

/// Removes what an extraction that ODM didn't survive left behind.
pub fn clean_leftover(marker: &Path) {
    let Ok(text) = std::fs::read_to_string(marker) else {
        return;
    };
    let dir = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v.get("dir")?.as_str().map(PathBuf::from));
    if let Some(dir) = dir {
        // Never anything but a folder this module made.
        let ours = dir
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with(TEMP_PREFIX));
        if ours && dir.is_absolute() && dir.exists() {
            if let Err(e) = std::fs::remove_dir_all(&dir) {
                tracing::warn!(dir = %dir.display(), "leftover of an extraction not removed: {e}");
                return;
            }
        }
    }
    let _ = std::fs::remove_file(marker);
}

/// A leading dot hides a folder on Linux; Windows needs the attribute.
#[cfg(windows)]
fn hide(dir: &Path, on: bool) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL,
    };
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    let flag = if on {
        FILE_ATTRIBUTE_HIDDEN
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    // SAFETY: `wide` is a NUL-terminated path. A failure only leaves the folder visible.
    unsafe { SetFileAttributesW(wide.as_ptr(), flag) };
}

#[cfg(not(windows))]
fn hide(_: &Path, _: bool) {}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    struct Case {
        root: tempfile::TempDir,
    }

    impl Case {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            std::fs::create_dir(root.path().join("out")).unwrap();
            Self { root }
        }
        fn path(&self, p: &str) -> PathBuf {
            self.root.path().join(p)
        }
        fn zip(&self, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
            let path = self.path(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
            for (name, body) in files {
                w.start_file(*name, SimpleFileOptions::default()).unwrap();
                w.write_all(body).unwrap();
            }
            w.finish().unwrap();
            path
        }
        fn run(&self, zips: &[PathBuf]) -> Result<Extracted, ExtractError> {
            self.run_with(zips, &CancellationToken::new(), &mut |_, _| {})
        }
        fn run_with(
            &self,
            zips: &[PathBuf],
            cancel: &CancellationToken,
            progress: &mut dyn FnMut(u64, u64),
        ) -> Result<Extracted, ExtractError> {
            extract(
                zips,
                &self.path("out"),
                "photos",
                &self.path("marker.json"),
                cancel,
                progress,
            )
        }
        /// Every file under `out`, with "/" separators, sorted.
        fn files(&self) -> Vec<String> {
            fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
                for e in std::fs::read_dir(dir).unwrap() {
                    let p = e.unwrap().path();
                    if p.is_dir() {
                        walk(&p, base, out);
                    } else {
                        let rel = p.strip_prefix(base).unwrap().to_string_lossy();
                        out.push(rel.replace('\\', "/"));
                    }
                }
            }
            let mut out = Vec::new();
            walk(&self.path("out"), &self.path("out"), &mut out);
            out.sort();
            out
        }
        fn nothing_left(&self) {
            assert_eq!(std::fs::read_dir(self.path("out")).unwrap().count(), 0);
            assert!(!self.path("marker.json").exists());
        }
    }

    #[test]
    fn several_zips_become_one_folder() {
        let c = Case::new();
        // The parts can sit in two folders after "Save on another drive".
        let a = c.zip(
            "c/a-001.zip",
            &[("m 01/1.nef", b"one"), ("m 02/3.arw", b"three")],
        );
        let b = c.zip("f/a-002.zip", &[("m 01/2.nef", b"two")]);
        assert_eq!(
            inspect(&[a.clone(), b.clone()]),
            Ok(Inspection {
                files: 3,
                bytes: 11
            })
        );
        let mut last = (0, 0);
        let r = c
            .run_with(&[a, b], &CancellationToken::new(), &mut |d, t| {
                last = (d, t)
            })
            .unwrap();
        assert_eq!((r.files, r.bytes, r.links_skipped), (3, 11, 0));
        assert_eq!(r.dir, c.path("out").join("photos"));
        assert_eq!(last, (11, 11));
        assert_eq!(
            c.files(),
            [
                "photos/m 01/1.nef",
                "photos/m 01/2.nef",
                "photos/m 02/3.arw"
            ]
        );
        assert_eq!(std::fs::read(r.dir.join("m 01/2.nef")).unwrap(), b"two");
        assert!(!c.path("marker.json").exists());
    }

    #[test]
    fn a_path_outside_the_folder_is_refused() {
        for bad in ["../x", "a/../../x", "/x", "C:/x", "\\x", "a\\..\\x"] {
            let c = Case::new();
            let z = c.zip("a.zip", &[("ok.txt", b"ok"), (bad, b"evil")]);
            let r = c.run(&[z]);
            assert!(
                matches!(&r, Err(ExtractError::Message(m)) if m.contains("outside the folder")),
                "{bad}: {r:?}"
            );
            c.nothing_left();
            assert!(!c.path("x").exists());
        }
    }

    #[test]
    fn a_damaged_zip_is_named_and_nothing_is_left() {
        let c = Case::new();
        let a = c.zip("a-001.zip", &[("1.bin", b"fine")]);
        let body: Vec<u8> = (0..50_000u32)
            .flat_map(|i| (i * 7919).to_le_bytes())
            .collect();
        let b = c.zip("a-002.zip", &[("2.bin", &body)]);
        let mut bytes = std::fs::read(&b).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0xff;
        std::fs::write(&b, &bytes).unwrap();
        let want = Err(message("a-002.zip is damaged. Download it again."));
        assert_eq!(c.run(&[a.clone(), b.clone()]), want);
        c.nothing_left();
        // A web page saved as a zip, and half a zip.
        std::fs::write(&b, "<!doctype html><title>Sign in</title>").unwrap();
        assert_eq!(c.run(&[a.clone(), b.clone()]), want);
        std::fs::write(&b, &bytes[..middle]).unwrap();
        assert_eq!(c.run(&[a.clone(), b.clone()]), want);
        std::fs::remove_file(&b).unwrap();
        assert_eq!(
            c.run(&[a, b]),
            Err(message("a-002.zip isn't in its folder any more."))
        );
        c.nothing_left();
    }

    #[test]
    fn cancel_leaves_nothing() {
        let c = Case::new();
        let z = c.zip("a.zip", &[("1", &[1; 100]), ("2", &[2; 100])]);
        let cancel = CancellationToken::new();
        let r = c.run_with(&[z], &cancel, &mut |_, _| cancel.cancel());
        assert_eq!(r, Err(ExtractError::Cancelled));
        c.nothing_left();
    }

    #[test]
    fn a_killed_run_is_cleaned_at_the_next_start() {
        let c = Case::new();
        let left = c.path("out").join(".odm-extract-abc");
        std::fs::create_dir_all(left.join("m")).unwrap();
        std::fs::write(left.join("m/1"), "half").unwrap();
        let marker = c.path("marker.json");
        std::fs::write(&marker, serde_json::json!({ "dir": left }).to_string()).unwrap();
        clean_leftover(&marker);
        c.nothing_left();
        clean_leftover(&marker);
    }

    #[test]
    fn a_marker_that_points_elsewhere_deletes_nothing() {
        let c = Case::new();
        let marker = c.path("marker.json");
        let mine = c.path("out").join("holiday");
        std::fs::create_dir(&mine).unwrap();
        for text in [
            serde_json::json!({ "dir": mine }).to_string(),
            serde_json::json!({ "dir": ".odm-extract-x" }).to_string(),
            "not json".into(),
        ] {
            std::fs::write(&marker, text).unwrap();
            clean_leftover(&marker);
            assert!(mine.exists());
            assert!(!marker.exists());
        }
    }

    #[test]
    fn the_same_file_twice_is_kept_once_and_different_ones_both() {
        let c = Case::new();
        let a = c.zip("1.zip", &[("m/a.jpg", b"same"), ("m/b.jpg", b"first")]);
        let b = c.zip("2.zip", &[("m/a.jpg", b"same"), ("m/B.jpg", b"other")]);
        let r = c.run(&[a, b]).unwrap();
        assert_eq!(r.files, 3);
        assert_eq!(
            c.files(),
            ["photos/m/B (1).jpg", "photos/m/a.jpg", "photos/m/b.jpg"]
        );
    }

    #[test]
    fn dates_are_kept() {
        let c = Case::new();
        let path = c.path("a.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let date = zip::DateTime::from_date_and_time(2026, 12, 13, 18, 2, 48).unwrap();
        w.start_file("a", SimpleFileOptions::default().last_modified_time(date))
            .unwrap();
        w.finish().unwrap();
        let r = c.run(&[path]).unwrap();
        let t = std::fs::metadata(r.dir.join("a"))
            .unwrap()
            .modified()
            .unwrap();
        let local = chrono::DateTime::<chrono::Local>::from(t);
        assert_eq!(local.format("%F %T").to_string(), "2026-12-13 18:02:48");
    }

    #[test]
    fn links_are_skipped_and_counted() {
        let c = Case::new();
        let path = c.path("a.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        w.add_symlink("link", "/etc/passwd", SimpleFileOptions::default())
            .unwrap();
        w.start_file("a", SimpleFileOptions::default()).unwrap();
        w.finish().unwrap();
        let r = c.run(&[path]).unwrap();
        assert_eq!((r.files, r.links_skipped), (1, 1));
        assert_eq!(c.files(), ["photos/a"]);
    }

    #[test]
    fn a_folder_name_that_is_taken_gets_a_number() {
        let c = Case::new();
        let z = c.zip("a.zip", &[("a", b"1")]);
        c.run(std::slice::from_ref(&z)).unwrap();
        let r = c.run(&[z]).unwrap();
        assert_eq!(r.dir, c.path("out").join("photos (1)"));
    }

    #[test]
    fn names_windows_cannot_use_are_changed() {
        assert_eq!(parts_of("a:b/con/x?.jpg"), None, "looks like a drive");
        let p = parts_of("ab/x?.jpg").unwrap();
        assert_eq!(p[0], "ab");
        assert!(!p[1].contains('?'));
    }

    /// One file over 4 GB, past the old zip format's limit. Zeros pack to a few MB.
    #[test]
    #[ignore = "writes 4.3 GB"]
    fn a_file_over_4_gb() {
        let c = Case::new();
        let path = c.path("big.zip");
        let size = (4u64 << 30) + 12_345;
        let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        w.start_file("big", SimpleFileOptions::default().large_file(true))
            .unwrap();
        std::io::copy(&mut std::io::repeat(0).take(size), &mut w).unwrap();
        w.finish().unwrap();
        let r = c.run(&[path]).unwrap();
        assert_eq!(std::fs::metadata(r.dir.join("big")).unwrap().len(), size);
    }

    /// `ODM_REAL_ZIPS`: zips separated by `|`. `ODM_REAL_OUT`: an existing folder.
    #[test]
    #[ignore = "needs real zips"]
    fn real_zips() {
        let zips: Vec<PathBuf> = std::env::var("ODM_REAL_ZIPS")
            .unwrap()
            .split('|')
            .map(PathBuf::from)
            .collect();
        let out = PathBuf::from(std::env::var_os("ODM_REAL_OUT").unwrap());
        let r = extract(
            &zips,
            &out,
            "real",
            &out.join("marker.json"),
            &CancellationToken::new(),
            &mut |_, _| {},
        )
        .unwrap();
        println!("{r:?}");
        assert_eq!(inspect(&zips).unwrap().files, r.files);
    }
}
