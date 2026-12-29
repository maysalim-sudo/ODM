# Google Drive Folders Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans, inline in one session. The user has ruled out subagent-driven work. Steps use checkbox (`- [ ]`) syntax for tracking.

**Status:** approved by the user on 2026-12-29. Starts after the current version is released.

**Goal:** the user gives ODM a shared or private Google Drive folder and gets every file in it, in its subfolders, without zips and without watching over it.

**Architecture:** A new engine module, `drive/`, reads Google's folder page and classifies its refusals with pure functions. Each file is an ordinary row of the new kind `drive`, tied to a `folders` row, and runs through the existing file download with its sign-in added from memory. The queue holds back rows whose folder waits (Google said slow down, or the sign-in ran out) the same way it holds back rows that don't fit on the drive.

**Tech Stack:** Rust (tokio, reqwest, rusqlite), Tauri 2, Svelte 5, MV3 extension, vitest.

**Spec:** `docs/superpowers/specs/2026-12-29-odm-drive-folders-design.md`

## Global Constraints

- **Start only after the current version is released.** New branch `feat/drive-folders` from `master` at that point. Commit per task. No push, merge or release without the user's word.
- No new crate that isn't already in `Cargo.lock`.
- Google addresses, exactly:
  - list: `https://drive.google.com/embeddedfolderview?id=<id>`
  - file: `https://drive.usercontent.google.com/download?id=<id>&export=download&confirm=t`
  - Google files: `https://docs.google.com/document/d/<id>/export?format=docx`, `.../spreadsheets/d/<id>/export?format=xlsx`, `.../presentation/d/<id>/export?format=pptx`
  - each gets `&resourcekey=<key>` when the link had one, and `&authuser=<n>` for a private folder.
- A Google cookie is never written to the database, settings, a log, an error message, an event or a file, test output included. Types that hold one implement `Debug` by hand and print `***`.
- Cookies go over HTTPS only, and only to the host they came from: `drive.google.com`, `docs.google.com`, `drive.usercontent.google.com`.
- At most 3 `drive` rows run at a time, one connection each, within the user's own limits. Size requests: 4 at a time.
- Waits after "too many requests": 15, 30, then 60 minutes. A file over its quota: every 3 hours, 8 times, then it fails.
- ODM doesn't get around Google's limits or an owner's "no downloads" setting.
- User-facing copy comes from the spec, word for word.
- Colours only through tokens in `app.css`. Motion respects `prefers-reduced-motion`. Must build on Linux.
- `CARGO_BUILD_JOBS=2`. While working, run only the touched crate's tests, split over parallel commands; the full suites run in Task 12.
- Database version 6 can't be opened by older ODMs. Never open the user's real data with this branch: every run of the app sets `ODM_DATA_DIR` to a folder in the scratchpad. A run also takes over the browser link, so ask the user first and register the installed ODM again afterwards.

## Review Focus

Inputs most likely to hurt a user, each pinned by a test in the task named:

1. Google changes its page: ODM says it can't read the folder, and never shows it as empty or shorter than it is (Task 2).
2. A sign-in leaks into the database, the log or another host (Tasks 4, 5, 8).
3. A sign-in or quota page arrives instead of a photo: it is never saved as the photo (Task 5).
4. A folder waits overnight: "When the queue is done" doesn't shut the PC down, and the folder goes on by itself (Task 6).
5. "Only what's new" never replaces a file that is already on the disk (Task 7).

---

### Task 1: The trials that are left

The user is needed for step 1. Results decide details in Tasks 2 and 5.

**Files:**
- Create: `crates/odm-engine/tests/fixtures/drive/*.html`
- Modify: the spec, "Results"

- [ ] **Step 1: Ask the user** to put these in a private test folder: a Google Doc, Sheet and Slides file, a Form, a shortcut to a file and to a folder, a subfolder, and two files with the same name. They open the list page and the three export links in their browser and send screenshots. Check that `authuser=1` works for a second account, if they have one.
- [ ] **Step 2: Ask the user to share that folder by link for a few minutes**, save its list page without a sign-in, then ask them to make it private again.
- [ ] **Step 3: Repeat the batch trial** on the test folder at a time the line is free: up to 5 GB, 3 at a time, in the background, compared by MD5. Record speed and any refusal, with the status, final address and page title of each.
- [ ] **Step 4: Save fixtures**, with names, ids and people replaced by made-up ones: `folder.html` (files, subfolders, Google files, shortcuts, same names), `empty.html`, `sign-in.html`, `not-found.html`, and `slow-down.html` and `quota.html`. If Google never refused, write the last two by hand from its published wording and mark them so in a comment.
- [ ] **Step 5: Add the results to the spec.** If private Docs don't convert, or a private folder fails for a second account, stop and ask the user.
- [ ] **Step 6: Commit** `test: Google Drive pages as fixtures`

---

### Task 2: Reading links, pages and names

**Files:**
- Create: `crates/odm-engine/src/drive/mod.rs`, `drive/link.rs`, `drive/page.rs`, `drive/names.rs`; register `pub mod drive;` in `lib.rs`

**Interfaces — produces:**

```rust
pub struct FolderLink { pub id: String, pub resource_key: Option<String>, pub account: Option<u8> }
pub fn parse_link(url: &str) -> Option<FolderLink>;

pub enum EntryKind { File, Folder, Document, Spreadsheet, Presentation, Unsupported }
pub struct Entry { pub id: String, pub name: String, pub kind: EntryKind }
pub struct FolderPage { pub title: String, pub entries: Vec<Entry> }
pub enum PageError { Layout }
pub fn parse_folder(html: &str) -> Result<FolderPage, PageError>;

pub enum Refusal { SlowDown, FileQuota, SignIn, Gone, Unknown }
/// `None`: the answer is the file. `body` is read only when the answer is a web page.
pub fn refusal(status: u16, final_url: &str, body: Option<&str>) -> Option<Refusal>;

/// Safe relative paths in the order given; the same input always gives the same names.
pub fn place(entries: &[(Vec<String>, Entry)]) -> Vec<PathBuf>;
```

- [ ] **Step 1: Write the failing tests**
  - `links`: `drive.google.com/drive/folders/ID`, `/drive/u/1/folders/ID` (account 1), `?usp=sharing`, `?resourcekey=0-abc`, `/open?id=ID`; `None` for `/file/d/ID/view`, `evil.com/drive/folders/ID`, `drive.google.com.evil.com/...`, an id with characters outside `[A-Za-z0-9_-]`.
  - `folder_page`: `folder.html` gives its exact names, ids and kinds, in order. HTML entities are decoded (`&amp;`, `&#39;`, `&quot;`).
  - `empty_is_empty`: `empty.html` gives `Ok` with no entries.
  - `changed_layout_is_an_error`: `Err(Layout)` for a page without `class="flip-entries"`, for one entry without an id or title, and for a number of `class="flip-entry"` blocks that differs from the entries read.
  - `refusals`: 429 → `SlowDown`; `slow-down.html` → `SlowDown`; `quota.html` → `FileQuota`; 401 or a final host of `accounts.google.com` → `SignIn`; 404 → `Gone`; any other web page → `Unknown`; 206 with a file → `None`.
  - `names`: `..`, `a/b`, `CON.txt` and `x. ` come out as `filename::sanitize` makes them and stay under the root; two `a.jpg` in one folder give `a.jpg` and `a (2).jpg`, the lower id first, whatever the input order; names that differ only in case count as the same; `Report` as a Document gives `Report.docx`.
- [ ] **Step 2: Run** `cargo test -p odm-engine drive::` — Expected: FAIL, functions missing
- [ ] **Step 3: Implement.** Split the page on `class="flip-entry"` and read the kind from the entry's link (`/file/d/`, `/drive/folders/`, `/document/d/`, `/spreadsheets/d/`, `/presentation/d/`, else `Unsupported`). No HTML crate.
- [ ] **Step 4: Run the same command** — Expected: PASS
- [ ] **Step 5: Commit** `feat(engine): read Google Drive folder pages`

---

### Task 3: Database version 6

**Files:**
- Modify: `crates/odm-store/src/migrations.rs`, `models.rs`, `repo.rs`, `lib.rs`
- Test: `crates/odm-store/tests/store.rs`

**Interfaces — produces:**

```rust
pub struct FolderRecord { pub id: String, pub remote_id: String, pub resource_key: Option<String>,
    pub account: Option<u8>, pub name: String, pub save_dir: String, pub private: bool, pub created_at: i64 }
// DownloadRecord gains: folder_id: Option<String>, remote_id: Option<String>
// DownloadRecord::new_drive(id, url, filename, save_dir, folder_id, remote_id): kind "drive",
//   filename_locked, auto_place false, max_connections 1
Store::insert_folder(FolderRecord, Vec<DownloadRecord>)      // one transaction
Store::list_folders() -> Vec<FolderRecord>
Store::folders_of_remote(remote_id) -> Vec<FolderRecord>     // newest first
Store::delete_empty_folders() -> usize
```

`V6`: table `folders`; `downloads.folder_id` (references `folders(id)`), `downloads.remote_id`; an index on `folder_id`.

- [ ] **Step 1: Write the failing tests:** `v5_database_migrates` (rows kept, new columns null); `a_copy_is_made_before_migrating` (a version 5 file leaves `odm.db.v5.bak`, which opens as version 5 with its rows; a new database leaves none; a copy that is already there is kept); `folder_and_files_go_in_together` (a duplicate download id leaves no folder behind); `empty_folders_go`.
- [ ] **Step 2: Run** `cargo test -p odm-store` — Expected: FAIL
- [ ] **Step 3: Implement.** The copy is `VACUUM INTO` a temporary name, then a rename, before the first migration. If it can't be made, `Store::open` fails and changes nothing.
- [ ] **Step 4: Run the same command** — Expected: PASS
- [ ] **Step 5: Commit** `feat(store): Google Drive folders`

---

### Task 4: Listing a folder, with sign-ins in memory

**Files:**
- Create: `crates/odm-engine/src/drive/login.rs`, `drive/client.rs`, `crates/odm-testserver/src/drive.rs`
- Modify: `config.rs` (endpoints), `download.rs` (`DownloadEnv.logins`)
- Test: `crates/odm-engine/tests/drive_list.rs`

**Interfaces — produces:**

```rust
pub struct Login { /* Cookie header per host; Debug prints *** */ }
impl Login {
    pub fn new(per_host: Vec<(String, String)>) -> Login;       // drops hosts outside the three
    pub fn header_for(&self, url: &Url) -> Option<HeaderValue>; // https and exact host only; marked sensitive
}
pub struct Logins;  // Clone, shared; keyed by Google's folder id
impl Logins { fn put(&self, remote_id: &str, Login); fn get(&self, remote_id: &str) -> Option<Login>; fn drop_for(&self, remote_id: &str); }

pub struct DriveEndpoints { pub list: String, pub file: String, pub docs: String } // default: Google's
pub enum Listed { Folder { path: Vec<String>, entries: Vec<Entry> }, Done { complete: bool } }
pub enum ListError { Private, NotFound, SlowDown, Layout, Network(OdmError) }
pub async fn list(env: &DownloadEnv, link: &FolderLink, tx: mpsc::Sender<Listed>, cancel: CancellationToken) -> Result<(), ListError>;
pub enum Sized { Bytes(u64), NoDownload, Refused(Refusal) }
pub async fn sizes(env: &DownloadEnv, link: &FolderLink, ids: Vec<String>, tx: mpsc::Sender<(String, Sized)>, cancel: CancellationToken);
```

For tests only, `Login` accepts `http://127.0.0.1` behind `#[cfg(any(test, feature = "test-hosts"))]`.

- [ ] **Step 1: Extend the test server:** a Drive tree with subfolders, a loop, a private switch that needs a cookie, sizes, and a switch per refusal. It counts requests and cookies per path, and can redirect to a second server.
- [ ] **Step 2: Write the failing tests**
  - `lists_subfolders_once`: a folder that contains itself is read once, and the list ends.
  - `an_unreadable_subfolder_is_said`: the rest is listed and `complete` is `false`.
  - `private_without_login`, `private_with_login`, `not_found`.
  - `cookies_stay_home`: a redirect to the second server carries no cookie; `header_for` gives `None` for `http://drive.google.com`, `drive.google.com.evil.com` and `google.com`.
  - `debug_hides_cookies`: `format!("{login:?}")` doesn't contain the value.
  - `sizes_four_at_a_time`: no more than 4 requests at once; cancelling stops them; a web page for a file is `NoDownload` only when Google says the owner turned downloads off.
- [ ] **Step 3: Run** `cargo test -p odm-engine --test drive_list` — Expected: FAIL
- [ ] **Step 4: Implement.** Subfolders are read one after another. A page is read up to 16 MB; a longer one is `Layout`.
- [ ] **Step 5: Run the same command** — Expected: PASS
- [ ] **Step 6: Commit** `feat(engine): list Google Drive folders`

---

### Task 5: Downloading one Drive file

**Files:**
- Create: `crates/odm-engine/src/drive/run.rs`
- Modify: `crates/odm-engine/src/download.rs`, `probe.rs`, `worker.rs`, `manager.rs` (`launch`: `"drive" => run_drive(...)`)
- Test: `crates/odm-engine/tests/drive_run.rs`

**Interfaces:**
- Consumes: `Logins`, `refusal`, `DownloadRecord.folder_id/remote_id`
- Produces: `Outcome::Refused(Refusal)`; `async fn request_headers(env: &DownloadEnv, rec: &DownloadRecord) -> Result<HeaderMap, OdmError>`, used at both places in `download.rs` that now call `get_headers`

- [ ] **Step 1: Write the failing tests**
  - `private_file_downloads`: right bytes, right size; `download_headers` has no row for it.
  - `nothing_secret_on_disk`: after a private download and a refused one, neither the database files nor the captured log contains the cookie value.
  - `refusal_pages_are_never_saved`: for each `Refusal`, from the probe and from the middle of the file, the outcome is `Refused`, no file has the final name, and what was already downloaded stays.
  - `a_429_is_not_hammered`: one 429 gives `Refused(SlowDown)` after one request, not after `max_attempts`.
  - `resumes_with_a_new_login`: stop halfway, replace the login, resume: the server sees a range request and the file is right.
  - `converted_file_restarts`: no length and no ranges; a drop in the middle starts it again and it completes.
  - `wrong_size_fails`: the file is shorter than the size Google gave.
- [ ] **Step 2: Run** `cargo test -p odm-engine --test drive_run` — Expected: FAIL
- [ ] **Step 3: Implement.** `run_drive` calls the existing file download. For kind `drive`, a 429, a 401/403 or a web page skips the retries; up to 64 KB of the page is read for `refusal`.
- [ ] **Step 4: Run** `cargo test -p odm-engine --test drive_run --test download --test regression --test behaviour` — Expected: PASS
- [ ] **Step 5: Commit** `feat(engine): download Google Drive files`

---

### Task 6: Folders that wait

**Files:**
- Create: `crates/odm-engine/src/drive/wait.rs` (pure)
- Modify: `crates/odm-engine/src/manager.rs`, `events.rs`
- Test: `crates/odm-engine/tests/drive_queue.rs`

**Interfaces — produces:**

```rust
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum Wait { SlowDown { until_ms: i64 }, SignIn }
pub struct Waits;
impl Waits {
    fn refused(&mut self, folder: &str, id: &str, r: &Refusal, now_ms: i64) -> Next; // Queue | Fail(OdmError)
    fn completed(&mut self, folder: &str);           // back to 15 minutes
    fn blocks(&self, folder: &str, id: &str, now_ms: i64) -> bool;
    fn try_now(&mut self, folder: &str);
}
EngineEvent::DriveWaits { waits: HashMap<String, Wait> }  // folder id → why; sent when it changes
EngineEvent::Reload                                        // many rows changed: read the list again
ManagerHandle::drive_login(remote_id: &str, Login); drive_try_now(folder_id: &str);
ManagerHandle::folders_needing_login() -> Vec<String>      // Google's folder ids
```

- [ ] **Step 1: Write the failing tests** (with the fake clock)
  - `waits_grow_and_reset`: 15, 30, 60, 60 minutes; after a finished file, 15 again. Three files refused at the same moment count once.
  - `quota_holds_one_file`: the other files go on; the file is tried again after 3 hours and fails after 8 tries.
  - `private_folder_without_login_never_starts`, also after a restart; it starts once `drive_login` arrives.
  - `three_at_a_time`: with `max_concurrent` 8, at most 3 `drive` rows run and an ordinary download still starts.
  - `a_waiting_folder_is_not_done`: `QueueDone` isn't sent while a folder waits.
  - `waiting_rows_stay_queued`: refused rows are `queued`, not `failed`, and the rest of the queue goes on.
  - `a_refused_login_is_not_tried_again`: the same cookies sent a second time don't start the folder; changed ones do, and so does **Try now**. The extension answers every minute, so without this ODM would knock on Google's door every minute.
  - `login_is_dropped`: when the folder's last row finishes or is removed, `Logins` has nothing for it.
- [ ] **Step 2: Run** `cargo test -p odm-engine --test drive_queue` — Expected: FAIL
- [ ] **Step 3: Implement.** Filter in `schedule()` next to `space.held`. `tick()` schedules when a wait has run out. Waits live in memory only.
- [ ] **Step 4: Run** `cargo test -p odm-engine --test drive_queue --test manager --test space` — Expected: PASS
- [ ] **Step 5: Commit** `feat(engine): wait when Google says so`

---

### Task 7: Adding a folder, and adding it again

**Files:**
- Create: `crates/odm-appcore/src/drive.rs`
- Modify: `crates/odm-engine/src/manager.rs` (`add_folder`), `dto.rs`, `bridge.rs`, `messages.rs`, the history rule beside `unfinished_sets`
- Test: `crates/odm-appcore/tests/drive.rs`

**Interfaces — produces:**

```rust
pub struct DriveFile { pub id: String, pub path: String, pub kind: EntryKind, pub size: Option<u64>, pub blocked: Option<String> }
pub struct Open { pub key: String, pub name: String, pub suggested_dir: String, pub private: bool, pub before: Option<Before> }
pub struct Before { pub save_dir: String, pub copy_dir: String }   // copy_dir: "photos 02 (2)"
pub fn already_there(files: &[DriveFile], dir: &Path) -> HashSet<String>; // same path and size; Google files: same path
pub async fn start(m: &ManagerHandle, key: &str, dir: &Path, chosen: Vec<DriveFile>) -> Result<String, String>;
UiEvent::DriveOpen { open }, DriveFiles { key, files }, DriveSizes { key, sizes }, DriveListed { key, error, complete }, DriveWaits { waits }
// DownloadDto gains folder: Option<FolderDto { id, name, private }>
```

- [ ] **Step 1: Write the failing tests**
  - `keeps_subfolders`: rows get the right `save_dir` and names.
  - `only_new`: 3 of 5 on disk with the right size are found; one with another size isn't; a `.docx` with the same name is.
  - `never_replaces`: with "Replace" as the user's setting, a Drive file whose name is taken by a file of another size is saved as `name (1).ext` and the old file is untouched.
  - `before_uses_the_newest_folder_that_exists`: a folder deleted from disk isn't offered.
  - `adds_in_one_go`: 700 files send one `Reload`, not 700 `Added`.
  - `history_keeps_unfinished_folders`: finished rows of an unfinished folder stay; when the last row goes, so does the folder.
  - `closing_drops_the_login`: closing the window without starting forgets the sign-in and stops the requests.
- [ ] **Step 2: Run** `cargo test -p odm-appcore --test drive` — Expected: FAIL
- [ ] **Step 3: Implement.** Use `set_override(id, ExistsPolicy::Rename)` for every Drive row, applied in `launch` so that it survives a restart. Paused and schedule settings apply as in `add_batch`.
- [ ] **Step 4: Run the same command** — Expected: PASS
- [ ] **Step 5: Commit** `feat(appcore): add Google Drive folders`

---

### Task 8: Messages between the browser and ODM

**Files:**
- Modify: `crates/odm-core/src/ipc.rs`, `crates/odm-appcore/src/ipc.rs`
- Test: `crates/odm-appcore/tests/ipc.rs`

**Interfaces — produces:**

```rust
cmd::ADD_DRIVE_FOLDER, cmd::DRIVE_LOGIN
pub struct AddDriveFolder { pub url: String, pub cookies: BTreeMap<String, String> /* host → header */ }
pub struct DriveLogin { pub folder: String, pub cookies: BTreeMap<String, String> }
// PingReply gains: drive_login: Vec<String>, left out when empty, only for the extension's own PING
```

`starts_app` is true for `ADD_DRIVE_FOLDER` and false for `DRIVE_LOGIN`.

- [ ] **Step 1: Write the failing tests:** `add_drive_folder_opens_the_window`; `a_link_that_is_no_folder_is_refused`; `login_only_for_a_folder_that_asked` (else `bad_payload`, and nothing is kept); `ping_lists_folders`; `cookies_are_not_logged` (log captured, both commands, also with a broken payload); `an_old_extension_still_works` (PING without the new field).
- [ ] **Step 2: Run** `cargo test -p odm-core ipc` and `cargo test -p odm-appcore --test ipc` — Expected: FAIL
- [ ] **Step 3: Implement.** `AddDriveFolder` and `DriveLogin` get a hand-written `Debug`; a parse error is answered without quoting the payload.
- [ ] **Step 4: Run the same commands** — Expected: PASS
- [ ] **Step 5: Commit** `feat: pass Google Drive folders from the browser`

---

### Task 9: The extension

**Files:**
- Create: `extension/src/lib/drive.ts`, `extension/src/lib/drive.test.ts`
- Modify: `extension/src/background.ts`, `popup.ts`, `popup.html`, `lib/protocol.ts`, `AMO-NOTES.md`

**Interfaces — produces:**

```ts
export const DRIVE_HOSTS = ["drive.google.com", "docs.google.com", "drive.usercontent.google.com"] as const;
export function driveFolder(url: string): { id: string; account: number } | null;
export type Known = Record<string, { storeId?: string; at: number }>; // folder id → where it was added; no cookies
export function loginsToSend(asked: string[], known: Known): string[];
```

- [ ] **Step 1: Write the failing tests:** folder addresses as in Task 2, and `null` for a file page or another host; `loginsToSend` leaves out folders this browser didn't add; what is stored for a folder contains no cookie; a message from a web page or content script asking for `odm-drive-folder` is refused (`sender.tab` set); the oldest of more than 50 known folders is dropped.
- [ ] **Step 2: Run** `pnpm test` in `extension` — Expected: FAIL
- [ ] **Step 3: Implement.** On a folder page the popup shows **Get this folder with ODM**; the right-click menu has the same entry (`contexts: ["page"]`, `documentUrlPatterns: ["https://drive.google.com/*"]`). Cookies are read per host with the tab's `cookieStoreId`. `checkForUpdate` already asks ODM every minute; it now also answers `drive_login`.
- [ ] **Step 4: Run** `pnpm test`, `pnpm build` — Expected: PASS, both targets built
- [ ] **Step 5: Commit** `feat(extension): get a Google Drive folder with ODM`

---

### Task 10: The list window

**Files:**
- Create: `app/src/components/DriveDialog.svelte`, `app/src/lib/drive.ts`, `drive.test.ts`, `drive.svelte.ts`
- Modify: `app/src-tauri/src/commands.rs`, `lib.rs` (`drive_open`, `drive_start`, `drive_close`), `app/src/lib/api.ts`, `types.ts`, `App.svelte`, `AddPanel.svelte`, `fileTree.ts`, `TorrentFiles.svelte`

**Interfaces — produces:**

```ts
export function isDriveFolder(text: string): boolean;
export function totalText(files: DriveFile[], sel: Set<string>): string; // "at least 12.4 GB" | "48.2 GB"
export function openError(kind: "private" | "not_found" | "empty" | "slow_down" | "layout" | "network"): string;
// FileNode.size becomes number | null; TorrentFiles takes blocked?: Map<number, string>
```

- [ ] **Step 1: Write the failing tests:** `totalText` with none, some and all sizes known, and with converted files, which never keep it at "at least"; every `openError` text from the spec; a blocked file can't be ticked, and ticking its folder leaves it out; files that arrive later are ticked unless the user unticked their folder; "Only what's new" unticks what is there and says "690 of 702 are already here."
- [ ] **Step 2: Run** `pnpm test` in `app` — Expected: FAIL
- [ ] **Step 3: Implement.** Pasting or dropping a folder link opens the window instead of the usual one. If ODM had the folder before, the window first asks **Only what's new** or **Full copy**. An incomplete list says "ODM couldn't read all of this folder" with **Try again**. Trees over 300 rows start with their folders closed. When a chosen file is over 100 MB, the window says "Google doesn't scan large files for viruses."
- [ ] **Step 4: Run** `pnpm test`, `pnpm check` — Expected: PASS, no errors
- [ ] **Step 5: Look at it** in the browser pane with a made-up folder: light, dark, narrow, 700 files, long names, keyboard only.
- [ ] **Step 6: Commit** `feat(app): choose files from a Google Drive folder`

---

### Task 11: The folder in the list

**Files:**
- Modify: `app/src/lib/sets.ts`, `sets.test.ts`, `downloads.svelte.ts`, `SetCard.svelte`, `SetNotes.svelte`, `DownloadTable.svelte`, `DownloadList.svelte`

**Interfaces — produces:** `ZipSet` becomes `RowSet` with `kind: "zip" | "drive"`; its key is `set:<zip set>` or `drive:<folder id>`. `waitText(set, waits, now): string | null`.

- [ ] **Step 1: Write the failing tests:** a Drive folder groups by folder id, also with one file and with files in several subfolders; two folders of the same name stay apart; zip sets behave as before; no Extract, missing-part or repeat notes on a Drive folder; "700 of 702 done, 2 failed"; `waitText` gives "Google asked ODM to slow down. Trying again at 14:20." and "Open your browser to continue: Google needs your sign-in again."; `collapse` of 5,000 rows takes under 50 ms.
- [ ] **Step 2: Run** `pnpm test` in `app` — Expected: FAIL
- [ ] **Step 3: Implement.** In `collapse`, push to the arrays instead of copying them, and filter once. An opened folder shows each file's path inside it. **Try now** appears with the slow-down wait, **Try again** with failed files. Rows of an opened folder are drawn 200 at a time.
- [ ] **Step 4: Run** `pnpm test`, `pnpm check` — Expected: PASS
- [ ] **Step 5: Look at it** in the browser pane, in both views: running, waiting, failed, finished.
- [ ] **Step 6: Commit** `feat(app): a Google Drive folder as one row`

---

### Task 12: Words, full checks and the user's test

**Files:**
- Modify: `README.md`, `CHANGELOG.md`, `store/PRIVACY.md`, `extension/AMO-NOTES.md`

- [ ] **Step 1: Write the texts.** Privacy: which cookies are read, when, that they stay in memory, and that they go only to Google. README: how to get a shared and a private folder, and the limits (Google may slow it down; changes to Google Docs aren't noticed).
- [ ] **Step 2: Run everything,** suites in parallel where they don't share a build: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `pnpm test`, `pnpm check` and `pnpm build` in `app` and `extension`. Expected: all pass. Linux build in Docker: passes.
- [ ] **Step 3: Review the whole branch** as a separate pass, with the Review Focus in hand. Search the diff for every place a cookie is formatted, logged or stored.
- [ ] **Step 4: Ask the user** for a time to test, then start a test build with its own `ODM_DATA_DIR`.
- [ ] **Step 5: Test by hand with the user:**
  - "photos 02", shared: list, start, stop, close and reopen ODM halfway; compare a sample with the local copy by MD5.
  - Their private folder, through the extension. This is the first time ODM itself lists a private folder. If Google refuses, stop and go back to the user.
  - Restart ODM during the private download: it goes on by itself while the browser is open.
  - Add the folder again, with **Only what's new**.
  - Search the test data folder for the cookie names `SID` and `__Secure-`: nothing found.
- [ ] **Step 6: Register the installed ODM again** from a Terminal tab and check that the browser link works.
- [ ] **Step 7: Commit** `docs: Google Drive folders`, and ask the user about the release.
