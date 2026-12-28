//! The zips Google Drive and Takeout split a big download into. The window groups them by the
//! same rule (`app/src/lib/sets.ts`).

/// The set a zip belongs to and its number in it, from a name like
/// `drive-download-20261228T135938Z-1-007.zip`. Nothing looser counts.
pub fn part_of(name: &str) -> Option<(&str, u32)> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let stem = name.len().checked_sub(4)?;
    if !name.get(stem..)?.eq_ignore_ascii_case(".zip") {
        return None;
    }
    let (set, part) = name.get(..stem)?.rsplit_once('-')?;
    if part.len() < 3 || !digits(part) {
        return None;
    }
    let (rest, number) = set.rsplit_once('-')?;
    let (title, stamp) = rest.rsplit_once('-')?;
    // 20261228T135938Z
    let time = stamp.get(9..15)?;
    let is_stamp = stamp.len() == 16
        && digits(stamp.get(..8)?)
        && stamp.get(8..9)?.eq_ignore_ascii_case("t")
        && digits(time)
        && stamp.get(15..)?.eq_ignore_ascii_case("z");
    if title.is_empty() || !is_stamp || !digits(number) {
        return None;
    }
    Some((set, part.parse().ok()?))
}

/// What the user called a set: its name without Google's date and numbers.
pub fn title(set: &str) -> &str {
    let without = |s: &str| s.rfind('-').unwrap_or(s.len());
    let rest = &set[..without(set)];
    &rest[..without(rest)]
}

#[cfg(test)]
mod tests {
    use super::{part_of, title};

    #[test]
    fn reads_googles_names() {
        assert_eq!(
            part_of("drive-download-20261228T135938Z-1-007.zip"),
            Some(("drive-download-20261228T135938Z-1", 7))
        );
        assert_eq!(
            part_of("photos 02-20261228T142109Z-1-017.ZIP"),
            Some(("photos 02-20261228T142109Z-1", 17))
        );
    }

    #[test]
    fn a_title_loses_googles_numbers() {
        assert_eq!(title("drive-download-20261228T135938Z-1"), "drive-download");
        assert_eq!(title("photos 02-20261228T142109Z-1"), "photos 02");
    }

    #[test]
    fn leaves_look_alikes_alone() {
        for name in [
            "photo-001.zip",
            "a-20261228T135938Z-1-007 (1).zip",
            "a-20261228T135938Z-1-07.zip",
            "a-20261228T135938Z-1-007.rar",
            "-20261228T135938Z-1-007.zip",
            "a-20261228X135938Z-1-007.zip",
            "é.zip",
            ".zip",
            "zip",
            "",
        ] {
            assert_eq!(part_of(name), None, "{name}");
        }
    }
}
