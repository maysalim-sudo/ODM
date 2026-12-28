//! Which waiting downloads fit on their drives.
//!
//! [`plan`] is the pure part: free space and what is left to write in, what must wait out.
//! [`RealDisks`] reads the drives.
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// ODM leaves this much free on every drive.
pub const RESERVE: u64 = 500_000_000;
/// A drive that doesn't answer within this doesn't hold a download up.
pub const DRIVE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq)]
pub struct Drive {
    /// The same for every folder on one drive.
    pub key: String,
    /// What the user calls it: "C:", or a mount point.
    pub label: String,
    pub free: u64,
}

/// Reads drives; a fake one stands in for it in tests.
pub trait Disks: Send + Sync {
    /// The drive that really holds `dir` (or its nearest existing parent), through any links;
    /// `None` when the system can't say.
    fn drive_of(&self, dir: &Path) -> Option<Drive>;
}

pub struct RealDisks;

/// A download, running or waiting, and what it still has to write (`None`: size unknown).
#[derive(Debug, Clone)]
pub struct Need {
    pub id: String,
    pub drive: Option<Drive>,
    pub left: Option<u64>,
    /// Some of it is on the drive already.
    pub started: bool,
}

/// A drive that is too full for the queue.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shortage {
    pub key: String,
    pub label: String,
    /// What the waiting downloads need in total.
    pub waiting: u64,
    pub free: u64,
    pub missing: u64,
    /// Waiting downloads whose size isn't known.
    pub unknown: u32,
    /// The downloads that don't fit on it, by id.
    pub held: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SpaceReport {
    /// The shortest drive first.
    pub drives: Vec<Shortage>,
    /// Waiting downloads that don't fit on any of them, by id, in queue order.
    pub held: Vec<String>,
}

/// What "Save on another drive" did.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Moved {
    pub moved: u32,
    /// Already started, so they stay where they are.
    pub stayed: u32,
}

/// "34.0 GB", counted in 1024s as the list does.
pub(crate) fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
}

struct Budget {
    drive: Drive,
    running: u64,
    /// Room for the waiting downloads, before any of them.
    room: u64,
    /// The same after those that fit.
    rest: u64,
    waiting: u64,
    unknown: u32,
    held: Vec<String>,
}

/// Walks the waiting downloads in queue order and holds those that don't fit next to what is
/// running and what is ahead of them.
pub fn plan(running: &[Need], waiting: &[Need]) -> SpaceReport {
    let mut drives: BTreeMap<String, Budget> = BTreeMap::new();
    for drive in running
        .iter()
        .chain(waiting)
        .filter_map(|n| n.drive.as_ref())
    {
        drives.entry(drive.key.clone()).or_insert_with(|| Budget {
            drive: drive.clone(),
            running: 0,
            room: 0,
            rest: 0,
            waiting: 0,
            unknown: 0,
            held: Vec::new(),
        });
    }
    for n in running {
        if let (Some(d), Some(left)) = (&n.drive, n.left) {
            if let Some(b) = drives.get_mut(&d.key) {
                b.running = b.running.saturating_add(left);
            }
        }
    }
    for b in drives.values_mut() {
        b.room = b
            .drive
            .free
            .saturating_sub(RESERVE)
            .saturating_sub(b.running);
        b.rest = b.room;
    }
    let mut held = Vec::new();
    for n in waiting {
        let Some(b) = n.drive.as_ref().and_then(|d| drives.get_mut(&d.key)) else {
            continue;
        };
        let Some(left) = n.left else {
            b.unknown += 1;
            continue;
        };
        b.waiting = b.waiting.saturating_add(left);
        if left <= b.rest {
            b.rest -= left;
        } else {
            b.held.push(n.id.clone());
            held.push(n.id.clone());
        }
    }
    let mut short: Vec<Shortage> = drives
        .into_values()
        .filter(|b| !b.held.is_empty())
        .map(|b| Shortage {
            key: b.drive.key,
            label: b.drive.label,
            waiting: b.waiting,
            free: b.drive.free,
            missing: b.waiting.saturating_sub(b.room),
            unknown: b.unknown,
            held: b.held,
        })
        .collect();
    short.sort_by_key(|s| std::cmp::Reverse(s.missing));
    SpaceReport {
        drives: short,
        held,
    }
}

/// `dir`, or its nearest parent that exists (ODM creates the rest).
fn existing(dir: &Path) -> Option<&Path> {
    let mut at = dir;
    while !at.exists() {
        at = at.parent()?;
    }
    Some(at)
}

/// Free bytes on the drive that holds `dir`, or of its nearest existing parent (a folder ODM
/// will create); `None` when the system can't say.
pub fn free_space(dir: &Path) -> Option<u64> {
    free_space_at(existing(dir)?)
}

impl Disks for RealDisks {
    fn drive_of(&self, dir: &Path) -> Option<Drive> {
        let at = existing(dir)?;
        // Through links: a folder on C: can really be on F:.
        let real: PathBuf = std::fs::canonicalize(at)
            .or_else(|_| std::path::absolute(at))
            .ok()?;
        let free = free_space_at(&real)?;
        let (key, label) = name_of(&real)?;
        Some(Drive { key, label, free })
    }
}

#[cfg(windows)]
fn name_of(real: &Path) -> Option<(String, String)> {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(p)) = real.components().next() else {
        return None;
    };
    let name = match p.kind() {
        Prefix::Disk(l) | Prefix::VerbatimDisk(l) => {
            format!("{}:", char::from(l).to_ascii_uppercase())
        }
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => format!(
            r"\\{}\{}",
            server.to_string_lossy(),
            share.to_string_lossy()
        ),
        _ => p.as_os_str().to_string_lossy().into_owned(),
    };
    Some((name.to_lowercase(), name))
}

#[cfg(unix)]
fn name_of(real: &Path) -> Option<(String, String)> {
    use std::os::unix::fs::MetadataExt;
    let key = std::fs::metadata(real).ok()?.dev().to_string();
    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let label = mounts
        .lines()
        .filter_map(|l| l.split(' ').nth(1))
        // Spaces and backslashes in mount points are written in octal.
        .map(|m| m.replace("\\040", " ").replace("\\134", "\\"))
        .filter(|m| real.starts_with(m))
        .max_by_key(String::len)
        .unwrap_or_else(|| "/".into());
    Some((key, label))
}

#[cfg(windows)]
fn free_space_at(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free: u64 = 0;
    // SAFETY: `wide` is a NUL-terminated path; the out pointer is a live u64.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

#[cfg(unix)]
fn free_space_at(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a NUL-terminated path; `s` is a live statvfs.
    let ok = unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0;
    ok.then(|| s.f_bavail as u64 * s.f_frsize as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    fn drive(key: &str, free: u64) -> Option<Drive> {
        Some(Drive {
            key: key.into(),
            label: format!("{}:", key.to_uppercase()),
            free,
        })
    }

    fn need(id: &str, drive: Option<Drive>, left: Option<u64>) -> Need {
        Need {
            id: id.into(),
            drive,
            left,
            started: false,
        }
    }

    #[test]
    fn fits_exactly_and_not_one_byte_more() {
        let c = || drive("c", 2 * GB + RESERVE);
        assert_eq!(
            plan(&[], &[need("a", c(), Some(2 * GB))]),
            SpaceReport::default()
        );
        let r = plan(&[], &[need("a", c(), Some(2 * GB + 1))]);
        assert_eq!(r.held, ["a"]);
        assert_eq!(r.drives[0].missing, 1);
    }

    #[test]
    fn a_running_download_keeps_its_share() {
        let c = || drive("c", 5 * GB);
        let r = plan(
            &[need("r", c(), Some(3 * GB))],
            &[need("w", c(), Some(2 * GB))],
        );
        assert_eq!(r.held, ["w"]);
    }

    #[test]
    fn a_smaller_one_behind_still_starts() {
        let c = || drive("c", 2 * GB + RESERVE);
        let r = plan(
            &[],
            &[need("big", c(), Some(5 * GB)), need("small", c(), Some(GB))],
        );
        assert_eq!(r.held, ["big"]);
        assert_eq!(r.drives[0].waiting, 6 * GB);
        assert_eq!(r.drives[0].missing, 4 * GB);
    }

    #[test]
    fn drives_are_counted_apart_and_the_shortest_comes_first() {
        let r = plan(
            &[],
            &[
                need("c1", drive("c", GB), Some(2 * GB)),
                need("d1", drive("d", 50 * GB), Some(2 * GB)),
                need("e1", drive("e", GB), Some(9 * GB)),
            ],
        );
        assert_eq!(r.held, ["c1", "e1"]);
        let labels: Vec<_> = r.drives.iter().map(|d| d.label.as_str()).collect();
        assert_eq!(labels, ["E:", "C:"]);
        assert_eq!(r.drives[0].held, ["e1"]);
    }

    #[test]
    fn unknown_sizes_are_never_held_but_counted() {
        let c = || drive("c", GB);
        assert_eq!(plan(&[], &[need("u", c(), None)]), SpaceReport::default());
        let r = plan(&[], &[need("u", c(), None), need("a", c(), Some(2 * GB))]);
        assert_eq!(r.held, ["a"]);
        assert_eq!(r.drives[0].unknown, 1);
    }

    #[test]
    fn an_unreadable_drive_holds_nothing() {
        assert_eq!(
            plan(&[], &[need("a", None, Some(u64::MAX))]),
            SpaceReport::default()
        );
    }

    #[test]
    fn a_drive_already_over_its_reserve_does_not_wrap_around() {
        let c = || drive("c", 100);
        let r = plan(
            &[need("r", c(), Some(u64::MAX))],
            &[need("a", c(), Some(1))],
        );
        assert_eq!(r.held, ["a"]);
    }

    /// The user's queue on 2026-12-28: 16 zips of 2.12 GB for 2.6 GB of free space.
    #[test]
    fn the_queue_that_asked_for_this() {
        let w: Vec<Need> = (0..16)
            .map(|i| {
                need(
                    &i.to_string(),
                    drive("c", 2_600_000_000),
                    Some(2_120_000_000),
                )
            })
            .collect();
        let r = plan(&[], &w);
        assert_eq!(r.held.len(), 16);
        assert_eq!(r.drives[0].missing, 31_820_000_000);
    }

    #[test]
    fn free_space_is_read_for_a_folder_and_for_one_not_made_yet() {
        let d = tempfile::tempdir().unwrap();
        let here = free_space(d.path()).expect("free space");
        assert!(here > 0);
        assert!(free_space(&d.path().join("Videos").join("new")).is_some());
    }

    #[test]
    fn a_folder_not_made_yet_is_on_its_parents_drive() {
        let d = tempfile::tempdir().unwrap();
        let a = RealDisks.drive_of(d.path()).unwrap();
        let b = RealDisks.drive_of(&d.path().join("x").join("y")).unwrap();
        assert_eq!((a.key, a.label), (b.key, b.label));
    }

    #[test]
    fn a_linked_folder_counts_on_its_target() {
        let d = tempfile::tempdir().unwrap();
        let (target, link) = (d.path().join("target"), d.path().join("link"));
        std::fs::create_dir(&target).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &link).unwrap();
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&link, &target])
            .output()
            .unwrap()
            .status
            .success());
        // Both are on one drive here; the canonical path is what tells drives apart.
        assert_eq!(
            std::fs::canonicalize(&link).unwrap(),
            std::fs::canonicalize(&target).unwrap()
        );
        assert_eq!(
            RealDisks.drive_of(&link).unwrap().key,
            RealDisks.drive_of(&target).unwrap().key
        );
    }

    /// Two real drives: `ODM_TEST_LINK` is a folder that links to another drive, and
    /// `ODM_TEST_TARGET` is a folder on that drive.
    #[test]
    #[ignore = "needs a folder linked to another drive"]
    fn a_link_to_another_drive_counts_there() {
        let link = PathBuf::from(std::env::var_os("ODM_TEST_LINK").unwrap());
        let target = PathBuf::from(std::env::var_os("ODM_TEST_TARGET").unwrap());
        let got = RealDisks.drive_of(&link).unwrap();
        assert_eq!(got.label, RealDisks.drive_of(&target).unwrap().label);
        assert_ne!(
            got.label,
            RealDisks.drive_of(link.parent().unwrap()).unwrap().label
        );
    }
}
