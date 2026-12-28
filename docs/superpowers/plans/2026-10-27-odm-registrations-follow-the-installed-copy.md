# Registrations Follow the Installed Copy: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Installing ODM always gives the installed copy. A test build can never take over the autostart entry, the browser link or the single-instance lock of an installed ODM, and anything left pointing at a copy that is gone or is not the installed one is repaired at start-up.

**Why (2026-10-27):** after installing `ODM-amd64.deb` (0.2.0) on Kubuntu, opening ODM from the menu showed "Could not connect to localhost: Connection refused". Since the Linux port test on 2026-10-23, `~/.config/autostart/ODM.desktop` had pointed at the debug build (`~/.cache/odm-target/debug/odm-app --background`). KDE started that build at every login. The installed ODM found it holding the single-instance lock and handed over to it, and the debug build loads its UI from `devUrl` (`http://localhost:1420`), which was not running. Fixed by hand that day; this plan makes it impossible.

**Root causes:**
1. The autostart entry is written only when Settings are saved (`api.rs`, `autostart.set_enabled(s.start_with_windows)`), never refreshed at start-up. It keeps whatever executable last saved it.
2. Debug and release builds share everything: the identifier `com.odm.app`, the data dir, the `odm.sock` socket, the single-instance lock, the native-messaging manifest `com.odm.host` and the autostart entry name `ODM`.
3. `tauri-plugin-autostart` writes `current_exe()`. Under an AppImage that is the temporary `/tmp/.mount_*` path, which is gone after quitting (the same bug `registration::stable_paths` fixed for the browser link).

**Tech Stack:** Rust (odm-appcore, app/src-tauri), Tauri 2 plugins (autostart, single-instance), Svelte 5 (BrowserDialog).

## Global Constraints

- Single branch `master`; commit after each task; **ask the user before any push**.
- Release behaviour on Windows stays the same: the HKCU Run entry, the HKCU native-messaging keys and the named pipe keep their names and values.
- Debug builds keep working end to end for development, but on their own names (see Task 1). `ODM_DEV_REGISTER=1` is the one switch that lets a debug build register under the release names, for testing the real flow.
- Checks: `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, `cd app && pnpm test && pnpm check`.

## Tasks

### Task 1: Debug builds live apart from release builds
**Files:** `crates/odm-core/src/ids.rs`, `crates/odm-appcore/src/pipe.rs`, `crates/odm-appcore/src/paths.rs`, `app/src-tauri/src/lib.rs`, `app/src-tauri/tauri.conf.json` (or a `tauri.dev.conf.json` merged with `--config` in `pnpm tauri dev`)

- [ ] `ids.rs`: one `fn flavour() -> &'static str` (`""` for release, `"-dev"` under `debug_assertions` unless `ODM_DEV_REGISTER=1`), used for the socket/pipe name (`odm-dev.sock`, `\\.\pipe\odm-dev`), the native host name (`com.odm.host.dev`), the data dir and the autostart app name (`ODM (dev)`).
- [ ] Single-instance: the plugin keys on the identifier, so the dev config uses `com.odm.app.dev`. Check that a release ODM and a debug ODM can run side by side, each with its own window.
- [ ] Test: `ids` unit tests for both flavours; an appcore test that the dev socket path differs from the release one.

### Task 2: Start-up repairs the autostart entry
**Files:** `crates/odm-appcore/src/autostart.rs`, `crates/odm-appcore/src/api.rs`, `app/src-tauri/src/lib.rs`

- [ ] Extend the `Autostart` trait with `fn target(&self) -> Option<PathBuf>` (what the entry starts now; None = no entry), and give `set_enabled` the executable to register.
- [ ] At start-up: if `start_with_windows` is on and `target()` is not this copy's stable app path (`registration::current_paths`: the AppImage file under `$APPIMAGE`), rewrite the entry. If the setting is off and an entry exists for this flavour, remove it.
- [ ] Linux: replace the plugin's `current_exe()` with the stable path, so an AppImage entry points at the `.AppImage` file. On Windows keep the plugin, passing the same path.
- [ ] Tests: the fake `Autostart` records calls; cases: entry missing, entry pointing elsewhere (repaired), entry correct (untouched), setting off with a stale entry (removed), AppImage path.

### Task 3: A newer installed copy wins the single-instance handover
**Files:** `app/src-tauri/src/lib.rs`, new `app/src-tauri/src/handover.rs`

- [ ] The second instance's argv carries `--from <exe path>`. When the running instance's executable no longer exists, or is not the path the system would launch (for example `/usr/bin/ODM` replaced it), it saves state, quits, and the newcomer starts in its place. This is the same quiet restart the updater does.
- [ ] Otherwise, the behaviour of today: show the window, open any magnet or `.torrent` argument.
- [ ] Test: pure decision function `should_hand_over(running: &Path, incoming: &Path, exists: impl Fn(&Path) -> bool) -> bool` with table tests.

### Task 4: A debug build without its dev server explains itself
**Files:** `app/src-tauri/src/lib.rs`

- [ ] In debug builds, before showing the window, try a TCP connect to the `devUrl` port. If it fails, show a dialog: "This is a development build of ODM. Its screens come from `pnpm dev` on port 1420, which isn't running. Start it, or open the installed ODM." Then quit, instead of showing the WebKit error page.

### Task 5: Browser panel and Repair cover autostart
**Files:** `crates/odm-appcore/src/integration.rs` (status), `app/src/components/BrowserDialog.svelte`, `app/src/lib/types.ts`

- [ ] `IntegrationStatus` gains `autostart: "ok" | "off" | "elsewhere"`; the panel shows "Start with system points at another copy of ODM" with the existing **Repair** button, which now rewrites the entry too.
- [ ] Tests: appcore status test for each value; vitest for the panel copy.

## Verification (user, on Kubuntu)

1. With the deb installed, run `pnpm tauri dev`: both copies run side by side, and `~/.config/autostart/ODM.desktop` still says `Exec=/usr/bin/ODM --background`.
2. Point `ODM.desktop` at a missing file by hand, then start ODM: the entry is repaired.
3. Run the AppImage with Start with system on, quit, log out and back in: ODM starts from the `.AppImage` file.
4. Leave an older copy running, install a newer deb, and open ODM from the menu: the new version opens.

## Not in scope

- Cleaning old data dirs or removing other users' registrations.
- Windows MSI and ARM64 (separate plan).
