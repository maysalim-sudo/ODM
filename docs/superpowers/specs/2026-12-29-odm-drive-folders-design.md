# ODM: Google Drive folders

**Status:** approved by the user on 2026-12-29. Trials (section 0) come before the plan.
**Goal:** the user gives ODM a Google Drive folder and gets every file in it, in the right subfolders, without zips, without counting parts and without watching over it.

**Ships in:** the release after the next one. The build now being tested goes out first.

## Why

On 2026-12-28 Google turned a folder of 1,132 photos into 23 zips. The login behind them expired and 13 failed. Zip sets made that easier to follow, but the zips are the problem: one failure costs 2 GB, and everything takes up space twice while it is extracted.

## What the user chose

- **Folders:** shared ("Anyone with the link") and private.
- **Sign-in for private folders:** the browser's own, kept in memory only.
- **First step:** show the list, then start.
- **Same folder again:** ask each time.
- **Google Docs, Sheets, Slides:** save as Word, Excel, PowerPoint.

## What is known

Tried on 2026-12-29 without signing in, on the shared folder "photos 02":

| Question | Answer |
|---|---|
| Listing | `drive.google.com/embeddedfolderview?id=<id>` gave all 702 files with names and ids, and no sizes |
| Direct download | `drive.usercontent.google.com/download?id=<id>&export=download&confirm=t` gave name, size, date and `Accept-Ranges: bytes` (3 files, first 1 KB) |
| Sizes | One small request per file: 40 files in 18 s, 4 at a time. 702 files would take about 5 minutes |

These are Google's public pages, not an official service for apps. Google can change them without notice.

## 0. Trials before building

Each is a throwaway script. The results are added to this spec before the plan is written.

| Trial | If it fails |
|---|---|
| **Private folder:** list it and fetch the first bytes of a file with the browser's sign-in. The user picks the folder and is present. The sign-in is not written to a file | Stop and go back to the user. Shared folders still go ahead |
| **Bigger batch:** a few GB of full downloads from a shared folder, to see when and how Google refuses | Lower the number of files at a time, or make the waits longer |
| **Subfolders, a Google Doc, a shortcut, two files with the same name** | Adjust sections 1 and 2 |
| **A folder of more than 1,000 files**, if one is available | ODM must notice an incomplete list and say so |

### Results, 2026-12-29

| Trial | Result |
|---|---|
| Private folder, list | Passed. Without a sign-in: 401. In the user's signed-in browser the same page lists the files |
| Private file, download | Passed. Without a sign-in: redirect to `accounts.google.com`. ODM's test build took the direct link from the browser and got the real name, type (`image/jpeg`) and size (2,959,361 bytes). It finished with the right size and starts as a JPEG |
| Bigger batch | 30 files, 1.48 GB, 3 at a time in 8 minutes: every file identical (MD5) to the copy from the Drive app, no refusal. Stopped there because the line became slow for every site. **Where Google's limit lies is still unknown** |
| Subfolders | Passed. A parent folder lists its three subfolders with names and ids; an empty one gives an empty list; a wrong id gives 404 |
| Google Sheet to `.xlsx` | Passed on Google's public sample. It redirects to `*.googleusercontent.com` and comes without a size or resume support |
| Not tried | A Google Doc inside a private folder, a shortcut, two files with the same name, more than 1,000 files |

What this changes:

- 401 means private, 404 means missing; the two messages in section 1 can rely on that.
- A converted Google file can't resume. After a pause or a dropped line it starts again.
- The redirect to `googleusercontent.com` carries no cookies (section 3). Whether private Docs still convert that way must be checked first when building; if not, that host is added to the list.
- The untried cases are the first steps of the plan. The folder's wait-and-retry rules stay as written, because the limit wasn't reached.

## 1. Adding a folder

- **Shared:** paste or drop the link in ODM. It recognises `drive.google.com/drive/folders/<id>`, also with `/u/<n>/`, and `open?id=<id>` when that is a folder. Any `resourcekey` in the link is kept.
- **Private:** on a Drive folder page, the extension's popup and right-click menu offer **Get this folder with ODM**. Only that click sends anything; a web page can't trigger it.
- A private link pasted in ODM shows: "This folder is private. Open it in your browser and click Get this folder with ODM." An empty or deleted folder gets its own message.

### The list window

- Files and subfolders with tick boxes, everything ticked. The torrent file tree is reused.
- Subfolders are read one after another and appear as they arrive. Each folder is read once, so a shortcut back to a parent can't loop.
- Sizes fill in, 4 at a time. Until all are known the total reads "at least 12.4 GB". Closing the window stops the requests.
- **Save to:** the usual download folder plus the Drive folder's name. **Start** works before all sizes are in.
- Google Docs become `.docx`, Sheets `.xlsx`, Slides `.pptx`. Other Google types (Forms, Sites, Maps) can't be downloaded and are shown greyed with the reason.
- Files whose owner turned off downloading are greyed too. ODM doesn't work around that.
- For files too large for Google's virus scan, Google shows a warning page. ODM goes past it and the window says: "Google doesn't scan large files for viruses."

### Names

- Names from Drive are made safe for the disk with ODM's existing rules. No name can lead outside the chosen folder.
- Drive allows two files with the same name in one folder. The second becomes `name (2).ext`, always the same one, decided by file id.

### The same folder again

If ODM has had this folder before, it asks:

- **Only what's new:** compares with the folder on disk. A file with the same path and size counts as there and is unticked: "690 of 702 are already here." A converted Google file has no size to compare, so it counts as there when the name exists; the window says changes to it won't be noticed.
- **Full copy:** saves to a new folder, `photos 02 (2)`.

## 2. Downloading

- One row that opens up, using the zip set's row and card. There is no Extract button. Rows belong to it by a stored folder id, not by their names.
- Pause, Resume, Stop, Queue, Speed and Remove act on the whole folder; a single file can still be handled alone.
- At most 3 files of Drive folders at a time, one connection each, within the user's own limits. The batch trial may change the 3.
- The space check applies as it does to any download.
- When a file ends, its size is compared with Google's. Converted files have none to compare.
- The row ends with "702 of 702", or "700 of 702. 2 failed" with the names and **Try again**.

### When Google refuses

| What Google says | What ODM does |
|---|---|
| Too many requests (429, or its "unusual traffic" page) | The whole folder waits 15 minutes, then 30, then 60 at most: "Google asked ODM to slow down. Trying again at 14:20." **Try now** skips the wait |
| This one file was downloaded too often (quota page) | Only that file waits, and is tried again every 3 hours for a day. The rest goes on |
| Sign-in page, or 401/403 on a private folder | The folder waits for the sign-in (section 3) |
| The file was deleted or is no longer shared | That file fails with the reason |
| A page ODM doesn't recognise | That file fails. The page is never saved as the file |

ODM doesn't try to get around Google's limits.

## 3. The Google sign-in

A Google sign-in opens far more than Drive, so this section is strict.

- The extension reads the cookies only for `drive.google.com`, `docs.google.com` and `drive.usercontent.google.com`, separately for each, and sends them over the existing local link. The account number (`/u/1/`) and the Firefox container go with them.
- The app keeps them in memory, for that folder only. They are never written to the database, settings, logs or error messages. **They don't go into `download_headers`**, where ODM keeps other downloads' cookies unencrypted; a private file's row stores only its folder id, and the engine asks for the cookie at the moment of each request.
- They are sent over HTTPS only, each to the host it came from. A redirect to any other host goes without them.
- They are dropped when the folder finishes, is stopped or removed, or when ODM closes.
- Shared folders never use them.

### When it runs out

- The folder waits: "Open your browser to continue: Google needs your sign-in again." Finished files and partly downloaded ones are kept.
- The extension already checks in with ODM regularly. ODM's answer says which folders need a sign-in, and the extension sends a new one only for folders the user added from that browser. When the browser is signed out or the account differs, the message asks the user to sign in to Google in the browser.
- After ODM restarts, the same happens by itself once the browser is open.

## 4. Where it goes

| Part | Place |
|---|---|
| Reading links, folder pages and Google's answers (pure functions, tested on saved pages) | new `odm-engine/src/drive/` |
| Folder waits, 3 at a time, sign-ins in memory | `odm-engine/src/manager.rs`, using `drive/` |
| Database version 6: table `folders` (id, Drive id, resource key, name, save folder, private, created); `downloads.folder_id` and `downloads.remote_id` | `odm-store/src/migrations.rs` |
| Messages `ADD_DRIVE_FOLDER` and `DRIVE_LOGIN`; the check-in reply lists folders that need a sign-in | `odm-core/src/ipc.rs`, `odm-appcore/src/ipc.rs` |
| Commands to list, size and start a folder | `odm-appcore/src/api.rs`, `app/src-tauri/src/commands.rs` |
| List window; folder row | new `DriveDialog.svelte`; `SetCard.svelte`, `sets.ts` |
| Button and menu entry | `extension/src/popup.ts`, `background.ts`, new `lib/drive.ts` |

**Going back:** after database version 6, ODM 0.5.0 can't open the list. The app makes a copy of the database before the upgrade, and test builds use their own data folder.

**Privacy text:** `store/PRIVACY.md`, `AMO-NOTES.md` and the README must describe the Google sign-in before this is released.

## 5. Tests

- **Reading pages:** links of every form, names with quotes, accents and slashes, subfolders, empty, private, deleted, changed page layout (must give an error, never an empty list).
- **Names:** `..`, reserved Windows names, duplicates.
- **Refusals:** each row of the table in section 2, on the local test server.
- **Sign-in:** after a private download, the database file and the log contain no cookie value; a redirect to another host carries none; an unanswered check-in leaves the folder waiting.
- **Again:** only new files are ticked; a file with another size is ticked.
- **By hand:** a real shared folder and the user's private one, stopped and resumed, with ODM restarted halfway.

## Left out

- Uploading, and keeping a folder in sync.
- OneDrive, Dropbox and other services.
- Collecting links from any web page (may follow; it could reuse the list window).
- Google's official sign-in (OAuth).
- A single private Drive file: clicking Download in the browser already covers it.
- Encrypting the cookies ODM stores for ordinary downloads. Worth doing, as its own change.
