# Queue Space Check and Zip Sets Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans, inline in one session. The user has ruled out subagent-driven work. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** ODM holds downloads that won't fit instead of failing them, shows Google's split zips as one row, and extracts a finished set into one folder.

**Architecture:** The engine works out which queued downloads fit, on every scheduling pass, with a pure function over free space and what is left to write. Zip sets are derived from file names, in TypeScript for the list and in Rust for the history rule; nothing is stored. Extraction is a blocking worker in `odm-appcore` that reports progress as UI events.

**Tech Stack:** Rust (tokio, rusqlite, `zip` 2), Tauri 2, Svelte 5, vitest.

**Spec:** `docs/superpowers/specs/2026-12-28-odm-space-and-zip-sets-design.md`

## Global Constraints

- Branch `feat/after-0.5.0`. Commit per task. No push, merge or release without the user's word.
- No database change. No crate that isn't already in `Cargo.lock`.
- Reserve per drive: `500_000_000` bytes.
- Set pattern, exactly: `^(.+-\d{8}T\d{6}Z-\d+)-(\d{3,})\.zip$`, case-insensitive on `.zip`.
- Colours only through tokens in `app.css` (`theme.test.ts` enforces it). Motion respects `prefers-reduced-motion`.
- Sizes in the interface come from `shortBytes` in `home.ts` (export it), which counts in 1024s and shows one decimal. The GB figures in the copy below are examples of wording; test fixtures use `1024 ** 3`.
- Must build on Linux as well: every Windows call has a unix counterpart.
- `CARGO_BUILD_JOBS=2`. While working, run only the touched crate's tests; the full suites run in Task 12.
- The user's installed ODM is running with real downloads. Never stop it or open its database for writing. Never start a dev or debug build of the app: at start-up it takes over the browser link, whatever data folder it uses. Interface checks use the browser pane; the first run of the real app is the user's own test, once their downloads are done.

## Review Focus

Inputs most likely to hurt a user, each pinned by a test in the task named:

1. A save folder that links to another drive is counted against the drive behind the link (Task 1).
2. A drive that can't be read (unplugged, network) holds nothing back and doesn't freeze the queue (Task 2).
3. A download learns its size, doesn't fit, goes back to waiting, and doesn't restart in a loop (Task 3).
4. A set whose parts sit in two folders, after "Save on another drive", still counts and extracts as one (Tasks 7, 10).
5. Extract is cancelled or ODM is killed: no folder that looks complete is left (Tasks 10, 11).

---

### Task 1: Which downloads fit

**Files:**
- Create: `crates/odm-engine/src/space.rs`; register it in `crates/odm-engine/src/lib.rs`
- Modify: `crates/odm-appcore/src/duplicates.rs` (move `free_space`, `free_space_at` and their test out; `pub use odm_engine::space::free_space;`), `crates/odm-engine/Cargo.toml` (`libc` for unix, `Win32_Storage_FileSystem`)

**Interfaces — produces:**

```rust
pub const RESERVE: u64 = 500_000_000;
#[derive(Debug, Clone, PartialEq)]
pub struct Drive { pub key: String, pub label: String, pub free: u64 }   // label "C:" or a mount path
pub trait Disks: Send + Sync { fn drive_of(&self, dir: &Path) -> Option<Drive>; }
pub struct RealDisks;                                                     // canonicalizes the nearest existing parent first
pub fn free_space(dir: &Path) -> Option<u64>;                             // unchanged behaviour

pub struct Need { pub id: String, pub drive: Option<Drive>, pub left: Option<u64> }  // left None = size unknown
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SpaceReport { pub drives: Vec<Shortage>, pub held: Vec<String> }
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shortage { pub key: String, pub label: String, pub waiting: u64, pub free: u64, pub missing: u64, pub unknown: u32 }
pub fn plan(running: &[Need], waiting: &[Need]) -> SpaceReport;           // waiting is in queue order
```

`plan`: each drive's budget is `free − RESERVE − Σ running.left`, floored at 0. Walk `waiting` in order; what fits is subtracted, what doesn't is held. `drives` lists only drives that hold something, largest `missing` first. `missing` is `Σ waiting.left − budget`.

- [ ] **Step 1: Write the failing tests** in `space.rs`

```rust
// n(id, left): a Need on drive C with `free` bytes; GB = 1e9
fits_exactly_and_not_one_byte_more   // free 2.5 GB: left 2.0 GB → held []; left 2.0 GB + 1 → held ["a"]
a_running_download_keeps_its_share   // free 5.0, running left 3.0, waiting 2.0 → held ["w"]
a_smaller_one_behind_still_starts    // free 2.5, waiting big 5.0, small 1.0 → held ["big"]
drives_are_counted_apart             // C short, D roomy → held only C's; drives.len() == 1
unknown_sizes_are_never_held         // left None → held [], and unknown == 1 when the drive is short for another row
an_unreadable_drive_holds_nothing    // drive None, left 9e18 → held []
today                                // free 2.6, 16 × 2.12 GB → missing == 31_820_000_000, all 16 held (2.12 GB is just over the 2.1 GB budget)
a_linked_folder_counts_on_its_target // unix symlink / windows junction: drive_of(link).key == drive_of(target).key
```

The junction test makes its link with `cmd /c mklink /J`, which needs no admin rights. Both folders are on one drive in CI, so it also asserts that the canonical path starts with the target's.

- [ ] **Step 2:** `cargo test -p odm-engine --lib space` — Expected: FAIL, `plan` not found
- [ ] **Step 3: Implement.** Windows key: the prefix of the canonical path (`\\?\C:` → `C:`). Unix key: `st_dev`; label: the longest mount point in `/proc/self/mounts` that contains the path.
- [ ] **Step 4:** the same command, then `cargo test -p odm-appcore --lib duplicates` — Expected: PASS
- [ ] **Step 5: Commit** `feat(engine): work out which downloads fit on their drive`

### Task 2: The queue holds what doesn't fit

**Files:**
- Modify: `crates/odm-engine/src/manager.rs` (`schedule`, `tick`, `struct Manager`, the constructor that takes `Clock`), `crates/odm-engine/src/events.rs`
- Test: `crates/odm-engine/tests/manager.rs`

**Interfaces:**
- Consumes: Task 1.
- Produces: `EngineEvent::Space(SpaceReport)` (tag `"space"`), sent only when the report changed; `ManagerHandle::space(&self) -> Result<SpaceReport, OdmError>`; `disks: Arc<dyn Disks>` passed beside `Arc<dyn Clock>`, `RealDisks` by default.

`update_space()` reads the queued rows in the store's queue order and the active ids, builds the `Need`s, calls `plan`, keeps the report and sends the event if it differs. `left` per kind: `file` = size − Σ chunk `written`; `torrent` = Σ (size − done) of selected files; `hls` and `site` = unknown.

`schedule()` calls `update_space()` before its early return for a full queue, and skips held ids, including those in `bypass`. `tick()` calls `schedule()` while anything is held.

- [ ] **Step 1: Write the failing tests** with a `FakeDisks` holding a settable free value

```rust
one_that_does_not_fit_waits          // free too small → state stays Queued, Space event names it
the_next_one_that_fits_starts        // big, then small → small completes, big still Queued
it_starts_once_there_is_room         // raise free, fire the timer → completes with no user action
start_now_does_not_skip_the_check    // resume(id, true) with no room → Queued
nothing_is_done_while_one_is_held    // small completes, big held → no QueueDone event
a_slow_drive_does_not_stop_the_queue // drive_of sleeps 10 s → the download starts within 5 s
held_again_after_a_restart           // new manager on the same store → space().held contains it
```

- [ ] **Step 2:** `cargo test -p odm-engine --test manager space` — Expected: FAIL to compile (`FakeDisks` / `space`)
- [ ] **Step 3: Implement.** Drive lookups run in `spawn_blocking` under a 2-second timeout; a timeout counts as `None`.
- [ ] **Step 4:** `cargo test -p odm-engine --test manager` — Expected: PASS, including the existing tests
- [ ] **Step 5: Commit** `feat(engine): a download that won't fit waits for space`

### Task 3: A size learned late

**Files:** Modify `crates/odm-engine/src/download.rs` (before `preallocate`), `manager.rs` (`finished`); test in `tests/manager.rs`

**Interfaces:** Produces `Outcome::NoSpace`. `run_download` returns it when `free − RESERVE < size − written`, before the part file is created. `DownloadEnv` gains `disks: Arc<dyn Disks>`.

`finished` maps `(None, NoSpace)` to `Queued`. The next `plan` uses the now-known size and is at least as strict, so the row is held and can't loop.

- [ ] **Step 1: Failing tests:** `a_size_learned_late_goes_back_to_waiting` (no part file on disk, state Queued, id in `held`) and `it_does_not_restart_in_a_loop` (the test server sees one probe across 5 timer ticks)
- [ ] **Step 2:** `cargo test -p odm-engine --test manager late` — Expected: FAIL
- [ ] **Step 3: Implement**
- [ ] **Step 4:** `cargo test -p odm-engine` — Expected: PASS
- [ ] **Step 5: Commit** `feat(engine): check the space again once a size is known`

### Task 4: Move the waiting ones, and tell the window

**Files:** Modify `manager.rs`, `crates/odm-appcore/src/bridge.rs`, `dto.rs`, `app/src-tauri/src/commands.rs`, `lib.rs`; tests in `tests/manager.rs` and `dto.rs`

**Interfaces — produces:**

```rust
pub struct Moved { pub moved: u32, pub stayed: u32 }                       // Serialize
ManagerHandle::move_waiting(&self, drive_key: String, dir: PathBuf) -> Result<Moved, OdmError>
UiEvent::Space { report: SpaceReport }                                     // {"type":"space","report":{…}}
#[tauri::command] space_status() -> SpaceReport
#[tauri::command] move_waiting(drive: String, dir: String) -> Moved
```

It moves queued rows on that drive with nothing written, through the existing `set_target` rules. `stayed` counts those that have started. Errors, with nothing changed:
- `"That folder is on the same drive. Choose another drive."`
- `"That drive is too full as well: 34.0 GB needed, 5.0 GB free."`

- [ ] **Step 1: Failing tests:** `moves_only_what_has_not_started`, `the_same_drive_is_refused`, `a_target_that_is_too_small_changes_nothing`, and the pinned JSON of `UiEvent::Space`
- [ ] **Step 2:** `cargo test -p odm-engine --test manager moves` — Expected: FAIL
- [ ] **Step 3: Implement**
- [ ] **Step 4:** `cargo test -p odm-engine --test manager && cargo test -p odm-appcore` — Expected: PASS
- [ ] **Step 5: Commit** `feat: move the waiting downloads to another drive`

### Task 5: The banner and the row's status

**Files:**
- Create: `app/src/lib/space.ts`, `space.test.ts`, `space.svelte.ts` (store, following `updates.svelte.ts`), `app/src/components/SpaceBanner.svelte`
- Modify: `types.ts`, `api.ts`, `model.ts` (`rowStatus`, `applyEvent` ignores `space`), `App.svelte` (below the error bar)

**Interfaces — produces:**

```ts
spaceText(r: SpaceReport): { title: string; detail: string } | null
bannerVisible(r: SpaceReport, hiddenAt: number | null): boolean  // hiddenAt = total missing when × was pressed
movedText(m: Moved, label: string): string
heldStatus(row: Row, r: SpaceReport): string | null
```

- [ ] **Step 1: Failing tests** with the exact copy

```ts
title  "C: is too full for the queue."             // two short drives: "C: and F: are too full for the queue."
detail "34.0 GB waiting, 2.6 GB free."             // unknown 2: "34.0 GB waiting + 2 of unknown size, 2.6 GB free."
movedText {16,1} "16 moved. 1 has already started and stays on C:."   // stayed 0: "16 moved."
heldStatus "Waiting for space: needs 2.0 GB on C:"
bannerVisible: hidden at 5 GB → false at 5 GB or less, true at more
```

- [ ] **Step 2:** `pnpm test space` in `app/` — Expected: FAIL
- [ ] **Step 3: Implement.** Buttons: **Save on another drive** (the existing `pickFolder`) and × (`aria-label="Hide"`). The banner is `role="status"`; errors go to `role="alert"`.
- [ ] **Step 4:** `pnpm test && pnpm check` — Expected: PASS, 0 errors
- [ ] **Step 5: Commit** `feat(app): say when a drive is too full for the queue`

### Task 6: Set names in Rust, and the history rule

**Files:** Create `crates/odm-core/src/zipset.rs`; modify `manager.rs` (`prune_history`), `crates/odm-store/src/{lib,repo}.rs`

**Interfaces — produces:** `zipset::part_of(name: &str) -> Option<(&str, u32)>` and `Store::delete_completed_before(cutoff: i64, keep: Vec<String>)`. `part_of` is written by hand: `odm-core` has no regex crate.

- [ ] **Step 1: Failing tests**

```rust
part_of("drive-download-20261228T135938Z-1-007.zip") == Some(("drive-download-20261228T135938Z-1", 7))
part_of("photos 02-20261228T142109Z-1-017.zip")     == Some(("photos 02-20261228T142109Z-1", 17))
None: "photo-001.zip", "a-20261228T135938Z-1-007 (1).zip", "a-20261228T135938Z-1-07.zip", "a-20261228T135938Z-1-007.rar"
history_keeps_a_set_until_it_is_whole   // tests/manager.rs: old finished part + queued part → both stay; all finished → pruned
```

- [ ] **Step 2:** `cargo test -p odm-core zipset` — Expected: FAIL
- [ ] **Step 3: Implement**
- [ ] **Step 4:** `cargo test -p odm-core && cargo test -p odm-store && cargo test -p odm-engine --test manager history` — Expected: PASS
- [ ] **Step 5: Commit** `feat: the history rule keeps a zip set until it is whole`

### Task 7: Grouping in the list (logic only)

**Files:** Create `app/src/lib/sets.ts`, `sets.test.ts`; modify `home.ts` (`moveInQueue`), `model.ts` (export `sortValue`)

**Interfaces — produces:**

```ts
zipPart(name: string): { set: string; part: number } | null          // same cases as Task 6
interface ZipSet { key: string; name: string; all: Row[]; shown: Row[]; done: number; missing: number[]; total: Row }
type Entry = { kind: "row"; row: Row } | { kind: "set"; set: ZipSet }
toEntries(shown: Row[], all: Row[], sort?: { key: SortKey; dir: SortDir }): Entry[]
setSummary(s: ZipSet): string
missingText(s: ZipSet): string | null
repeatText(s: ZipSet, others: ZipSet[]): string | null
canExtract(s: ZipSet): boolean                                       // every row in `all` completed, at least 2
moveBlock(ids: string[], block: string[], to: "top" | "up" | "down" | number): string[]
```

`total` is a stand-in `Row` with summed size, bytes and speed, so `ProgressBar`, sorting and status text are reused. Its size is `null` if any part's is. `state`: failed, else downloading, else queued, else paused, else completed. `name` is the key without `-<date>-<n>`. A set needs two rows in `all`; the folder is not part of the key.

- [ ] **Step 1: Failing tests**

```ts
23 rows, 7 completed, 1 downloading → one entry; setSummary "7 of 23 done · 14.9 GB of 48.2 GB"
one lone "-001.zip" row              → stays a plain row
parts 1,2,4,6 → missing [3,5]; missingText "Parts 3 and 5 aren't in the list"; one gap: "Part 5 isn't in the list"
parts in two folders                 → one set
filter shows 2 of 23                 → shown.length 2, all.length 23, summary still "of 23"
card view: one failed part → Needs you; none failed, one active → Downloading
repeatText with an unfinished other Google set →
  "You already have a Google Drive set waiting (23 zips, 48.2 GB). This may be the same files."
repeatText when the other set is finished → null
moveBlock keeps the block's own order at the top, in the middle and at the end
```

- [ ] **Step 2:** `pnpm test sets` — Expected: FAIL
- [ ] **Step 3: Implement**
- [ ] **Step 4:** `pnpm test && pnpm check` — Expected: PASS
- [ ] **Step 5: Commit** `feat(app): group Google's split zips into sets`

### Task 8: The set row in the table

**Files:** Create `app/src/components/SetRow.svelte`; modify `DownloadTable.svelte`, `downloads.svelte.ts`, `App.svelte` (`oncontextmenu`)

**Interfaces — produces:** `downloads.openSets: Set<string>`, `downloads.toggleSet(key)`, `downloads.selectMany(ids: string[], mode: "one" | "toggle")`. A set row carries `data-set={key}`.

- [ ] **Step 1: Failing tests** for `selectMany`: `one` replaces the selection; `toggle` removes the ids if all are selected, else adds them; range selection across a closed set includes its parts
- [ ] **Step 2:** `pnpm test selection` — Expected: FAIL
- [ ] **Step 3: Implement.** The arrow is a real button with `aria-expanded` and the label "Show the 23 zips" / "Hide the 23 zips". Left and Right arrow keys close and open the focused row. Opened parts are indented and otherwise ordinary rows. Right-click selects the set's parts and opens the existing menu.
- [ ] **Step 4:** `pnpm test && pnpm check` — Expected: PASS
- [ ] **Step 5: Look at it** in the browser pane, with a throwaway preview page that fakes `__TAURI_INTERNALS__` and holds today's 23 + 17 zips: closed, open, one part selected, whole set selected, 900 px wide. Delete the page before committing.
- [ ] **Step 6: Commit** `feat(app): a zip set is one row in the table`

### Task 9: The set in the card view

**Files:** Modify `DownloadList.svelte`, `SetRow.svelte` (card form), `App.svelte`

**Interfaces — consumes:** Task 7's `toEntries`, `moveBlock`, `repeatText`; Task 8's store functions.

- [ ] **Step 1: Failing tests** in `home.test.ts`: `lineLabel` of a set is its first waiting part's place; `sortQueueBySize` keeps a set together, using its total
- [ ] **Step 2:** `pnpm test home` — Expected: FAIL
- [ ] **Step 3: Implement.** The set sits in one group, drags and moves as one block, and shows the gap and repeat lines under its name. × on the repeat line hides it for this session. **Show it** selects the other set and scrolls to it.
- [ ] **Step 4:** `pnpm test && pnpm check` — Expected: PASS
- [ ] **Step 5: Look at it** as in Task 8, including dragging a set above and below single rows
- [ ] **Step 6: Commit** `feat(app): zip sets in the card view, and a note about possible repeats`

### Task 10: Extracting

**Files:** Create `crates/odm-appcore/src/extract.rs`; `chrono` in its `Cargo.toml` (already used by the engine)

**Interfaces — produces:**

```rust
pub struct Inspection { pub files: u64, pub bytes: u64 }
pub struct Extracted { pub dir: PathBuf, pub files: u64, pub bytes: u64, pub links_skipped: u64 }
pub enum ExtractError { Cancelled, Message(String) }
pub fn inspect(zips: &[PathBuf]) -> Result<Inspection, ExtractError>;
pub fn extract(zips: &[PathBuf], parent: &Path, name: &str, marker: &Path,
               cancel: &CancellationToken, on_progress: &mut dyn FnMut(u64, u64)) -> Result<Extracted, ExtractError>;
pub fn clean_leftover(marker: &Path);
```

`marker` is `<data dir>/extracting.json`, holding the temporary folder's path. `clean_leftover` deletes that folder only if its name starts with `.odm-extract-`. Work happens in `<parent>/.odm-extract-<uuid>`, hidden on Windows, and is renamed at the end to a name from `odm_core::filename::unique_name`.

- [ ] **Step 1: Failing tests**, with zips built in the test by `zip::ZipWriter`

```rust
several_zips_become_one_folder            // also when the zips sit in two folders
a_path_outside_the_folder_is_refused      // "../x", "/x", "C:/x" → Message; parent has no new entry
a_damaged_zip_is_named                    // flip a byte → "b-…-002.zip is damaged. Download it again."; nothing left behind
cancel_leaves_nothing                     // cancel in the first on_progress → Cancelled; no folder, no marker
a_killed_run_is_cleaned_at_the_next_start // marker + folder on disk → clean_leftover removes both
a_marker_that_points_elsewhere_is_ignored // the marker names a normal folder → that folder survives
the_same_file_twice_is_kept_once          // same path, CRC and size
different_files_with_one_name_are_kept    // "a.jpg" and "a (1).jpg"
dates_are_kept                            // extended timestamp; else the DOS date as local time
links_are_skipped_and_counted
a_folder_name_that_is_taken_gets_a_number
```

- [ ] **Step 2:** `cargo test -p odm-appcore --lib extract` — Expected: FAIL
- [ ] **Step 3: Implement.** Paths go through `enclosed_name`; a `None` stops the whole run. Each path component goes through `odm_core::filename::sanitize`, for Windows' reserved names. Reading an entry to its end checks its CRC. Cancel is checked for every 1 MB written.
- [ ] **Step 4:** the same command — Expected: PASS
- [ ] **Step 5: One zip over 4 GB**, as an `#[ignore]`d test with zeros, which compress to a few MB: `cargo test -p odm-appcore --lib extract -- --ignored` — Expected: PASS
- [ ] **Step 6: Commit** `feat(appcore): extract a zip set into one folder`

### Task 11: The Extract button

**Files:** Modify `manager.rs` (`Cmd::Reserve`), `dto.rs`, `commands.rs`, `lib.rs`, `types.ts`, `api.ts`, `SetRow.svelte`; create `app/src/lib/extract.ts`, `extract.test.ts`, `extract.svelte.ts`

**Interfaces — produces:**

```rust
ManagerHandle::reserve(&self, r: Option<(PathBuf, u64)>)                   // counted as running in `plan`
#[tauri::command] extract_inspect(ids: Vec<String>, parent: Option<String>) -> { files, bytes, free, fits }
#[tauri::command] extract_start(key: String, ids: Vec<String>, parent: Option<String>) -> ()
#[tauri::command] extract_cancel() -> ()
UiEvent::ExtractProgress { key, done, total }
UiEvent::ExtractDone { key, dir: Option<String>, files, bytes, error: Option<String> }  // both None = cancelled
```

A second `extract_start` returns `"ODM is already extracting another set."` The reservation shrinks as data is written and is cleared on every exit. `clean_leftover` runs at start-up.

- [ ] **Step 1: Failing tests:** `a_reservation_holds_a_download` (engine) and the copy in `extract.test.ts`

```ts
"Extracting 38%"
"440 files extracted."                 // links: "440 files extracted. 2 links were skipped."
"Not enough space: 48.5 GB needed, 12.0 GB free."
"Part 5 isn't in the list. Extract without it?"
"Delete the 23 zips (48.2 GB)? The extracted files stay."
```

- [ ] **Step 2:** `pnpm test extract` and `cargo test -p odm-engine --test manager reservation` — Expected: FAIL
- [ ] **Step 3: Implement.** Extract → a question if parts are missing → space check, with **Choose another folder** if it doesn't fit → progress and **Cancel** → **Open folder** and **Delete the zips**. Delete asks first, then uses the existing remove with files.
- [ ] **Step 4:** both commands, then `pnpm check` — Expected: PASS
- [ ] **Step 5: Look at every state** in the preview page
- [ ] **Step 6: Commit** `feat: extract a finished zip set with one click`

### Task 11b: A sign-in page is not a download (added 2026-12-28, approved by the user)

Google's login behind captured links expires after about two hours. The server then answers `200` with its sign-in page, which ODM wrote into the part file and counted as progress; resuming later could build a damaged zip on top of it.

**Files:** Modify `crates/odm-engine/src/worker.rs`, `download.rs`; test in `tests/regression.rs` (the test server gains a fault that answers `200 text/html`)

- [ ] **Step 1: Failing tests:** a download whose stored type isn't HTML and that gets `200 text/html` fails with `link_expired`, writes nothing and keeps the bytes it already had; a page saved on purpose (`.html`) still downloads
- [ ] **Step 2:** `cargo test -p odm-engine --test regression` — Expected: FAIL
- [ ] **Step 3: Implement**, reusing `ErrorKind::LinkExpired` and its "Paste new link" fix
- [ ] **Step 4:** the engine's suites — Expected: PASS
- [ ] **Step 5: Commit** `fix(engine): a sign-in page is never saved as part of a file`

### Task 12: Words, full checks, and a real try

**Files:** Modify `CHANGELOG.md` (Unreleased), `README.md`, `store/PRIVACY.md`

- [ ] **Step 1: Write** the changelog entries for the space check, zip sets, extracting, Polite mode and Update extension. In the README and PRIVACY: "Polite mode, off by default, times a connection to 1.1.1.1, 8.8.8.8 and 9.9.9.9 while downloads run, to see how busy your line is. It sends nothing."
- [ ] **Step 2: Full checks**, JS beside Rust: `pnpm test && pnpm check` in `app/` and `extension/`; `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace -- --test-threads=4` — Expected: all PASS
- [ ] **Step 3: Linux:** build in the existing `odm-linux-build` Docker image, if Docker is running — Expected: packages written
- [ ] **Step 4: Real extraction:** an `#[ignore]`d test in `extract.rs` that reads the zips named in `ODM_REAL_ZIPS` and writes to a temporary folder on F:. Run it on two of the user's finished zips, which it only reads. Compare the file count and three checksums with Python's `zipfile`, then delete the temporary folder
- [ ] **Step 5: Review** the whole branch diff against the spec and Review Focus, as a separate pass. It is a self-review, because the user doesn't want subagents; say so when reporting
- [ ] **Step 6: Commit** `docs: changelog, README and privacy for the next release`, then hand over for the user's own test in the real app: today's 23 zips in both views, the banner, Extract, Polite mode and Update extension. Afterwards point the browser link back with `odm-host --register`. No push or release

## Spec coverage

| Spec | Tasks |
|---|---|
| What counts, holding | 1, 2, 3 |
| Banner, save on another drive | 4, 5 |
| Set pattern, row, missing parts, history rule | 6, 7, 8, 9 |
| Possible repeats | 7, 9 |
| Extracting and its rules | 10, 11 |
| Privacy text, tests by hand | 12 |
