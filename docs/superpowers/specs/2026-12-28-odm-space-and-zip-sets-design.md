# ODM: queue space check and zip sets

**Status:** approved by the user on 2026-12-28. Plan: `docs/superpowers/plans/2026-12-28-odm-space-and-zip-sets.md`.
**Goal:** a big Google Drive download finishes without the user having to watch the disk, count parts or unzip 23 files by hand.

## Why

On 2026-12-28 a shared folder of photos arrived as 23 zips (48 GB), and one of its subfolders was added again as 17 more (35 GB). They filled the list with 40 rows. C: had 2.6 GB free and the queue needed about 34 GB more for the first set alone. ODM said nothing, and the next zips would have failed one by one with "The disk is full".

## What the user chose

- **Low space:** warn and hold. Downloads that fit continue; one that won't fit waits instead of failing.
- **Zip sets:** one row that opens up.
- **Extracting:** offer an Extract button. The zips stay until the user deletes them.

## 1. Space check

### What counts

For each drive: free space, minus what the running downloads still have to write, compared with what the waiting downloads need.

- Counted as waiting: rows in state `queued`. Paused rows aren't counted, because they won't start by themselves.
- A row needs `size − bytes written`. Part files are sparse, so space is used up only as data arrives.
- ODM keeps 500 MB free on each drive.
- A row with no known size can't be counted. The banner says so: "+ 2 of unknown size".
- The drive is found from the real location of the folder, so a folder that links to another drive counts against that drive. This is the user's own setup: `Downloads\ODM\Compressed` on C: links to F:.

### Holding

Before the queue starts a download, it checks that the download fits.

- If it doesn't fit, it stays `queued` and is marked as held. The queue goes on to the next one that fits.
- Its status reads "Waiting for space: needs 2.0 GB on C:".
- ODM checks again whenever a download ends and on the existing timer. Freeing space is enough; nothing has to be clicked.
- "Start now" doesn't skip the check, because the download would only fail later.
- A download of unknown size starts as it does today. When its size arrives and doesn't fit, it goes back to waiting before anything is written.
- If the disk fills up anyway because of another program, the download fails with "The disk is full", as today.
- Held downloads count as unfinished, so "When the queue is done" (sleep, shut down) doesn't run while any are held.

Held is not a new database state. The engine keeps it in memory and works it out again at start-up.

### The banner

It shows above the list while a drive is short, in the style of the update banner:

> **C: is too full for the queue.** 34.0 GB waiting, 2.6 GB free. **[Save on another drive]** [×]

- One banner, for the drive that is shortest. "and F:" is added when a second drive is short too.
- × hides it until the amount missing grows or ODM restarts. Held rows keep their status either way.
- **Save on another drive** opens the folder picker. The waiting downloads for that drive that haven't started move to the chosen folder. If that folder is too full as well, ODM says so and changes nothing.
- A download that has already written data stays where it is. The result says so: "16 moved. 1 has already started and stays on C:."

## 2. Zip sets

### What is a set

Two or more rows whose names match Google's pattern: `<name>-<date>T<time>Z-<n>-<part>.zip`, for example `drive-download-20261228T135938Z-1-007.zip`. The part before the last number is the set.

Only this pattern counts in this version. A looser rule would group files that only look alike, such as `photo-001.zip`. Other split archives (`.part1.rar`, `.7z.001`) are left out: they need a different extractor.

Nothing is stored. The set is worked out from the names, so sets already in the list are grouped at once.

### The row

> ▸ **drive-download-20261228T135938Z** · 7 of 23 done · 14.9 of 48.2 GB · 3.7 MB/s · 2 h 30 min left

- The arrow opens and closes it. It starts closed. ODM remembers open sets until it closes.
- Size, progress, speed and time left are totals of its parts.
- Clicking the row selects all its parts, so the action bar, right-click menu, speed limits, queue moves and Remove work on the set without new code paths.
- **In the table** it sorts by its totals, like any row. **In the card view** it sits in one group: Needs you if any part failed, else Downloading, else Up next, else Finished. In Up next it moves as one block.
- Tab counts still count files, so they match the engine's numbers.
- When filtering by tab or type, a set shows only the parts that match.

### Missing parts

- A gap in the numbers is shown: "Part 5 isn't in the list".
- ODM can't know Google's total, so it can't notice missing parts at the end. "7 of 23" means 23 in the list. The spec accepts this limit.
- "Remove finished downloads after N days" skips finished parts of a set until every part in the list is finished.

### Possible repeats

When a set arrives while another set from Google Drive isn't finished, the new row shows:

> You already have a Google Drive set waiting (23 zips, 48.2 GB). This may be the same files. **[Show it]** [×]

It never blocks. Google's names and links don't say what is inside, so ODM can't be sure.

## 3. Extracting

When every part in the list is finished, the set row shows **Extract**.

1. ODM reads the zips' tables of contents and adds up the unpacked size.
2. It checks the space, with the same 500 MB margin. If it doesn't fit, it says how much is missing and offers another folder.
3. It extracts into one new folder next to the zips, named after the set without Google's date and numbers: `drive-download`, or `drive-download (1)` if taken.
4. The row shows progress and **Cancel**.
5. At the end: "440 files extracted. **[Open folder]** **[Delete the zips]**".

Rules:

- Files go to a hidden temporary folder first, which is renamed at the end. Cancel, an error or a crash never leaves a half-filled folder that looks complete. ODM removes leftovers at the next start.
- Every file's checksum is verified. A damaged zip stops the extraction and is named: "drive-download-…-014.zip is damaged. Download it again."
- A path that would land outside the folder (`..`, absolute paths) stops the extraction. Links inside a zip are skipped and counted.
- The same path in two zips: identical files are kept once; different files are both kept, the second as "name (1)".
- File dates are kept, which matters for photos.
- With a gap in the numbers, Extract first asks: "Part 5 isn't in the list. Extract without it?"
- One extraction at a time. Downloads go on meanwhile, and extraction space is subtracted from the free space the queue sees.
- **Delete the zips** asks first and gives the size. It uses the existing Remove with "delete file".
- Password-protected zips aren't supported and say so. Google doesn't make them.

## Where the code goes

| Piece | Place |
|---|---|
| Free space and the real drive of a folder | `free_space` moves from `odm-appcore/duplicates.rs` to new `odm-engine/src/space.rs`; appcore re-exports it |
| Which waiting rows fit (pure function: rows and drives in, held ids and shortages out) | `odm-engine/src/space.rs` |
| Holding, and the check once a size is known | `manager.rs` (`schedule`, `check_queue_done`), `download.rs` before `preallocate` |
| Set names in Rust (for the history rule) | `odm-core/src/zipset.rs` |
| `space` event and `space_status` command; `move_waiting` over the existing `set_target` | `odm-appcore`, `app/src-tauri/src/commands.rs` |
| Extraction with progress and cancel, using the `zip` crate already in use | new `odm-appcore/src/extract.rs` |
| Grouping, totals, gaps, repeats (pure) | new `app/src/lib/sets.ts` |
| Set row in both views; space banner | new `SetRow.svelte`, `SpaceBanner.svelte`; `DownloadTable.svelte`, `DownloadList.svelte` |

No database change and no new dependency.

## Tests

- **Space:** fits exactly; one byte short; two drives; a running download's remaining bytes; unknown sizes; a big one is held while a smaller one behind it starts; held again after a restart; no "queue is done" while something is held; a linked folder counts against its real drive.
- **Moving:** started downloads stay; a target that is too small changes nothing.
- **Sets:** Google's pattern, names with spaces (`photos 02-…`), look-alikes that must not group, gaps, totals with an unknown size, group choice in the card view, filters.
- **Extracting:** several zips into one folder; `..` and absolute paths refused; a damaged zip; cancel and leftovers; the same path twice, identical and different; dates kept; a zip over 4 GB.
- **By hand, before release:** copies of the user's real 23 zips, in both views.

## Also in this release

Polite mode and the Update extension button, already written, are committed first on the same branch (`feat/after-0.5.0`).

Polite mode measures the line by connecting to 1.1.1.1, 8.8.8.8 and 9.9.9.9 while it is on. The README and `store/PRIVACY.md` say ODM contacts only GitHub on its own, so both need a sentence before the release.

## Left out

- Downloading a Drive folder directly (step 2, with an rclone trial first).
- `.rar` and `.7z` sets.
- Looking inside waiting zips to prove a repeat.
- Extracting a single ordinary zip.
