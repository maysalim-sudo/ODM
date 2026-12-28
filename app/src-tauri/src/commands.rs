use odm_appcore::api::{self, AddArgs, BatchResult, ConfirmArgs, Suggestion};
use odm_appcore::dto::{DetailDto, DownloadDto, TorrentFileDto, UiEvent};
use odm_appcore::integration::{self, IntegrationStatus};
use odm_appcore::offers::OfferDto;
use odm_appcore::tools::{self, ToolSources, ToolsStatus};
use odm_appcore::torrent::TorrentInput;
use odm_appcore::Settings;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::AppState;

type Res<T> = Result<T, String>;

fn msg(e: odm_core::OdmError) -> String {
    api::user_message(&e)
}

#[tauri::command]
pub async fn list_downloads(state: State<'_, AppState>) -> Res<Vec<DownloadDto>> {
    api::list(&state.manager).await
}

#[tauri::command]
pub async fn get_detail(state: State<'_, AppState>, id: String) -> Res<Option<DetailDto>> {
    api::detail(&state.manager, &id).await
}

fn starts_paused(state: &AppState) -> bool {
    api::starts_paused(&state.settings.lock().unwrap())
}

#[tauri::command]
pub async fn add_download(state: State<'_, AppState>, args: AddArgs) -> Res<String> {
    let args = api::with_start_mode(&state.settings.lock().unwrap(), args);
    api::add(&state.manager, args).await
}

#[tauri::command]
pub async fn add_batch(
    state: State<'_, AppState>,
    text: String,
    save_dir: Option<String>,
) -> Res<BatchResult> {
    let paused = starts_paused(&state);
    api::add_batch(&state.manager, &text, save_dir, paused).await
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TorrentInputDto {
    Magnet { text: String },
    File { path: String },
}

#[derive(Debug, Serialize)]
pub struct TorrentAddedDto {
    pub id: String,
    pub existing: bool,
}

/// Adds a torrent and tells the window: the confirm dialog for a new one, or the
/// existing row for one already in the list.
pub async fn open_torrent(app: &AppHandle, input: TorrentInput) -> Res<TorrentAddedDto> {
    let state = app.state::<AppState>();
    let http = {
        let cfg = state.settings.lock().unwrap().to_engine_config();
        odm_engine::download::build_client(&cfg)
    };
    let added = api::add_torrent(&state.manager, &state.pending, &http, input).await?;
    let ev = if added.existing {
        UiEvent::Focus {
            id: added.id.clone(),
        }
    } else {
        UiEvent::ConfirmDownload {
            id: added.id.clone(),
        }
    };
    if let Err(e) = app.emit(crate::EVENT, &ev) {
        tracing::warn!("could not send an event to the window: {e}");
    }
    Ok(TorrentAddedDto {
        id: added.id,
        existing: added.existing,
    })
}

#[tauri::command]
pub async fn add_torrent(app: AppHandle, input: TorrentInputDto) -> Res<TorrentAddedDto> {
    let input = match input {
        TorrentInputDto::Magnet { text } => TorrentInput::Text(text),
        TorrentInputDto::File { path } => TorrentInput::File(PathBuf::from(path)),
    };
    open_torrent(&app, input).await
}

#[tauri::command]
pub async fn torrent_files(state: State<'_, AppState>, id: String) -> Res<Vec<TorrentFileDto>> {
    api::torrent_files(&state.manager, &id).await
}

#[tauri::command]
pub async fn set_torrent_files(
    state: State<'_, AppState>,
    id: String,
    selected: Vec<usize>,
) -> Res<()> {
    state
        .manager
        .set_torrent_files(&id, selected)
        .await
        .map_err(msg)
}

/// Picks a `.torrent` file.
#[tauri::command]
pub async fn pick_torrent_file(app: AppHandle) -> Res<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("Torrent files", &["torrent"])
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())
}

/// The answer to "<name> already exists": replace, keep_both or cancel.
#[tauri::command]
pub async fn answer_exists(
    state: State<'_, AppState>,
    id: String,
    choice: odm_engine::ExistsChoice,
) -> Res<()> {
    api::answer_exists(&state.manager, &id, choice).await
}

/// A download's own speed limit in KB/s; null removes it.
#[tauri::command]
pub async fn set_download_limit(
    state: State<'_, AppState>,
    id: String,
    kbps: Option<u64>,
) -> Res<()> {
    api::set_download_limit(&state.manager, &id, kbps).await
}

#[tauri::command]
pub async fn reorder_queue(state: State<'_, AppState>, ids: Vec<String>) -> Res<()> {
    api::reorder_queue(&state.manager, ids).await
}

/// Which waiting downloads don't fit on their drives.
#[tauri::command]
pub async fn space_status(state: State<'_, AppState>) -> Res<odm_engine::space::SpaceReport> {
    state.manager.space().await.map_err(msg)
}

/// Saves the waiting downloads of `drive` (its key in the space report) in `dir` instead.
#[tauri::command]
pub async fn move_waiting(
    state: State<'_, AppState>,
    drive: String,
    dir: String,
) -> Res<odm_engine::space::Moved> {
    state
        .manager
        .move_waiting(drive, dir.into())
        .await
        .map_err(msg)
}

/// In the data folder while an extraction runs; names its temporary folder.
pub const EXTRACT_MARKER: &str = "extracting.json";
/// How often the window hears about an extraction.
const EXTRACT_EVERY: std::time::Duration = std::time::Duration::from_millis(300);

#[derive(serde::Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ExtractStart {
    Started,
    NoSpace { needed: u64, free: u64 },
}

/// Extracts the zips `ids` of the set `key` into one new folder, in `parent` or next to the first
/// zip. Progress and the end arrive as `ExtractProgress` and `ExtractDone`.
#[tauri::command]
pub async fn extract_start(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
    ids: Vec<String>,
    parent: Option<String>,
) -> Res<ExtractStart> {
    use odm_appcore::extract::{self, ExtractError};
    let mut zips = Vec::new();
    let mut set = None;
    for id in &ids {
        let (rec, _) = state
            .manager
            .get(id)
            .await
            .map_err(msg)?
            .ok_or("One of the zips has left the list.")?;
        let (name, part) =
            odm_core::zipset::part_of(&rec.filename).ok_or("That isn't a set of zips.")?;
        set.get_or_insert_with(|| odm_core::zipset::title(name).to_string());
        zips.push((
            part,
            std::path::Path::new(&rec.save_dir).join(&rec.filename),
        ));
    }
    zips.sort();
    let zips: Vec<_> = zips.into_iter().map(|(_, p)| p).collect();
    let title = set.ok_or("That isn't a set of zips.")?;
    let parent = match parent {
        Some(p) => std::path::PathBuf::from(p),
        None => zips[0].parent().map(Into::into).unwrap_or_default(),
    };

    let cancel = tokio_util::sync::CancellationToken::new();
    {
        let mut running = state.extracting.lock().unwrap();
        if running.is_some() {
            return Err("ODM is already extracting another set.".into());
        }
        *running = Some(cancel.clone());
    }
    let done = |app: &AppHandle| *app.state::<AppState>().extracting.lock().unwrap() = None;
    let text = |e: ExtractError| match e {
        ExtractError::Cancelled => String::new(),
        ExtractError::Message(m) => m,
    };
    let (look, at) = (zips.clone(), parent.clone());
    let looked = tauri::async_runtime::spawn_blocking(move || {
        extract::inspect(&look).map(|i| (i, odm_appcore::duplicates::free_space(&at)))
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(text));
    let (found, free) = match looked {
        Ok(r) => r,
        Err(e) => {
            done(&app);
            return Err(e);
        }
    };
    let room = free.map(|f| f.saturating_sub(odm_engine::space::RESERVE));
    if let Some(free) = room.filter(|r| found.bytes > *r) {
        done(&app);
        return Ok(ExtractStart::NoSpace {
            needed: found.bytes,
            free,
        });
    }

    let marker = state.paths.data_dir.join(EXTRACT_MARKER);
    let manager = state.manager.clone();
    let _ = manager.reserve(Some((parent.clone(), found.bytes))).await;
    tauri::async_runtime::spawn(async move {
        let (events, name, dir, keep) = (app.clone(), key.clone(), parent.clone(), manager.clone());
        let result = tauri::async_runtime::spawn_blocking(move || {
            let mut told = std::time::Instant::now();
            extract::extract(
                &zips,
                &parent,
                &title,
                &marker,
                &cancel,
                &mut |done, total| {
                    if told.elapsed() < EXTRACT_EVERY {
                        return;
                    }
                    told = std::time::Instant::now();
                    let ev = UiEvent::ExtractProgress {
                        key: name.clone(),
                        done,
                        total,
                    };
                    let _ = events.emit(crate::EVENT, &ev);
                    // In order, from this thread: a late one after the end would keep the space taken.
                    let left = Some((dir.clone(), total.saturating_sub(done)));
                    let _ = tauri::async_runtime::block_on(keep.reserve(left));
                },
            )
        })
        .await
        .unwrap_or_else(|e| Err(ExtractError::Message(e.to_string())));
        done(&app);
        let mut ev = UiEvent::ExtractDone {
            key: key.clone(),
            folder: None,
            files: 0,
            links_skipped: 0,
            error: None,
        };
        if let UiEvent::ExtractDone {
            folder,
            files,
            links_skipped,
            error,
            ..
        } = &mut ev
        {
            match result {
                Ok(r) => {
                    tracing::info!(files = r.files, "extracted a zip set");
                    *folder = Some(r.dir.to_string_lossy().into_owned());
                    (*files, *links_skipped) = (r.files, r.links_skipped);
                    let state = app.state::<AppState>();
                    state.extracted.lock().unwrap().insert(key, r.dir);
                }
                Err(ExtractError::Cancelled) => {}
                Err(ExtractError::Message(m)) => {
                    tracing::warn!("extraction failed: {m}");
                    *error = Some(m);
                }
            }
        }
        if let Err(e) = app.emit(crate::EVENT, &ev) {
            tracing::warn!("could not tell the window the extraction ended: {e}");
        }
        let _ = manager.reserve(None).await;
    });
    Ok(ExtractStart::Started)
}

#[tauri::command]
pub fn extract_cancel(state: State<'_, AppState>) {
    if let Some(c) = state.extracting.lock().unwrap().as_ref() {
        c.cancel();
    }
}

/// Opens the folder the set `key` was extracted into.
#[tauri::command]
pub fn open_extracted(app: AppHandle, state: State<'_, AppState>, key: String) -> Res<()> {
    let dir = state.extracted.lock().unwrap().get(&key).cloned();
    match dir.filter(|d| d.is_dir()) {
        Some(d) => app
            .opener()
            .open_path(d.to_string_lossy(), None::<&str>)
            .map_err(|e| e.to_string()),
        None => Err("The folder isn't there any more.".into()),
    }
}

/// Cancels the countdown "When the queue is done" started (sleep, shut down or quit).
#[tauri::command]
pub async fn cancel_after_queue(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    // `shutdown /a` runs a program; keep it off the async workers.
    let power = state.power.clone();
    let ev = tauri::async_runtime::spawn_blocking(move || power.cancel_pending())
        .await
        .map_err(|e| e.to_string())?;
    if let Some(ev) = ev {
        if let Err(e) = app.emit(crate::EVENT, &ev) {
            tracing::warn!("could not send an event to the window: {e}");
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn suggest(state: State<'_, AppState>, url: String) -> Res<Suggestion> {
    // The guard is a temporary: it is dropped before the await.
    let cfg = state.settings.lock().unwrap().to_engine_config();
    api::suggest(&url, &cfg).await
}

#[tauri::command]
pub async fn pause(state: State<'_, AppState>, ids: Vec<String>) -> Res<()> {
    for id in ids {
        state.manager.pause(&id).await.map_err(msg)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn resume(state: State<'_, AppState>, ids: Vec<String>) -> Res<()> {
    for id in ids {
        state.manager.resume(&id).await.map_err(msg)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn cancel(state: State<'_, AppState>, ids: Vec<String>, delete_file: bool) -> Res<()> {
    for id in ids {
        state.manager.cancel(&id, delete_file).await.map_err(msg)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn remove(state: State<'_, AppState>, ids: Vec<String>, delete_file: bool) -> Res<()> {
    for id in ids {
        state.manager.remove(&id, delete_file).await.map_err(msg)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn pause_all(state: State<'_, AppState>) -> Res<()> {
    state.manager.pause_all().await.map_err(msg)
}

#[tauri::command]
pub async fn resume_all(state: State<'_, AppState>) -> Res<()> {
    state.manager.resume_all().await.map_err(msg)
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

/// "Start ODM with Windows" through `tauri-plugin-autostart`: an HKCU Run entry that starts
/// ODM with `--background`, so it opens in the tray.
struct PluginAutostart<'a>(&'a AppHandle);

impl odm_appcore::autostart::Autostart for PluginAutostart<'_> {
    fn set_enabled(&self, on: bool) -> Result<(), String> {
        use tauri_plugin_autostart::ManagerExt;
        let a = self.0.autolaunch();
        if on { a.enable() } else { a.disable() }.map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Res<Settings> {
    apply_settings(&app, &state, settings).await
}

/// Saves settings and applies them; the Settings page and the tray both come through here.
/// Afterwards the window hears about the result (`odm://settings`) and the tray's speed menu
/// shows the limit now in force.
pub async fn apply_settings(
    app: &AppHandle,
    state: &AppState,
    settings: Settings,
) -> Res<Settings> {
    // One save at a time: each reads the settings the previous one stored.
    let _one_at_a_time = state.settings_save.lock().await;
    let prev = state.settings.lock().unwrap().clone();
    let (saved, warnings) = api::update_settings(
        &state.manager,
        &state.paths.settings,
        &prev,
        settings,
        &PluginAutostart(app),
    )
    .await?;
    for w in warnings {
        tracing::warn!("settings: {w}");
    }
    *state.settings.lock().unwrap() = saved.clone();
    // "Prevent sleep" applies at once, not at the next download change.
    let active = state.manager.active_count().await.unwrap_or(0);
    state.power.set_activity(active, saved.prevent_sleep);
    crate::shell::sync_speed_menu(app, saved.speed_limit_kbps);
    crate::shell::sync_polite_menu(app, saved.polite_mode);
    if let Err(e) = app.emit(crate::SETTINGS_EVENT, &saved) {
        tracing::warn!("could not send the settings to the window: {e}");
    }
    Ok(saved)
}

async fn file_path(state: &State<'_, AppState>, id: &str) -> Res<(PathBuf, PathBuf)> {
    let (rec, _) = state
        .manager
        .get(id)
        .await
        .map_err(msg)?
        .ok_or("That download no longer exists.")?;
    let dir = PathBuf::from(&rec.save_dir);
    Ok((dir.join(&rec.filename), dir))
}

#[tauri::command]
pub async fn open_file(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<()> {
    let (file, _) = file_path(&state, &id).await?;
    if !file.exists() {
        return Err("The file is not there. It may have been moved or deleted.".into());
    }
    app.opener()
        .open_path(file.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_page(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<()> {
    let (rec, _) = state
        .manager
        .get(&id)
        .await
        .map_err(msg)?
        .ok_or("That download is gone.")?;
    // Only a web page the download came from, never a file or another scheme.
    let page = rec
        .page_url
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .ok_or("ODM doesn't know the page this came from.")?;
    app.opener()
        .open_url(page, None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_folder(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<()> {
    let (file, dir) = file_path(&state, &id).await?;
    if file.exists() {
        app.opener()
            .reveal_item_in_dir(&file)
            .map_err(|e| e.to_string())
    } else if dir.exists() {
        app.opener()
            .open_path(dir.to_string_lossy(), None::<&str>)
            .map_err(|e| e.to_string())
    } else {
        Err("The folder is not there yet.".into())
    }
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle, start: Option<String>) -> Res<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = app.dialog().file();
        if let Some(s) = start.filter(|s| !s.trim().is_empty()) {
            dialog = dialog.set_directory(s);
        }
        dialog
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())
}

/// Picks a program (`.exe`), for the FFmpeg and yt-dlp locations.
#[tauri::command]
pub async fn pick_program(app: AppHandle, start: Option<String>) -> Res<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = app.dialog().file().add_filter("Programs", &["exe"]);
        if let Some(dir) = start
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| PathBuf::from(s).parent().map(PathBuf::from))
        {
            dialog = dialog.set_directory(dir);
        }
        dialog
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())
}

/// The settings a new install starts with, for "Restore defaults".
#[tauri::command]
pub fn default_settings() -> Settings {
    Settings::default()
}

/// Opens ODM's own folders: `"logs"` or `"data"`.
#[tauri::command]
pub fn open_app_folder(app: AppHandle, state: State<'_, AppState>, kind: String) -> Res<()> {
    let dir = match kind.as_str() {
        "logs" => &state.paths.logs,
        "data" => &state.paths.data_dir,
        _ => return Err("Unknown folder.".into()),
    };
    if let Err(e) = std::fs::create_dir_all(dir) {
        tracing::warn!("could not create {}: {e}", dir.display());
    }
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_offers(state: State<'_, AppState>) -> Vec<OfferDto> {
    state.offers.list()
}

#[tauri::command]
pub async fn resolve_offer(
    state: State<'_, AppState>,
    offer_id: String,
    reuse: bool,
) -> Res<String> {
    api::resolve_offer(&state.manager, &state.offers, &offer_id, reuse).await
}

#[tauri::command]
pub fn list_pending_confirms(state: State<'_, AppState>) -> Vec<String> {
    state.pending.list()
}

#[tauri::command]
pub async fn confirm_download(state: State<'_, AppState>, args: ConfirmArgs) -> Res<()> {
    api::confirm_download(&state.manager, &state.pending, args).await
}

#[tauri::command]
pub async fn refresh_url(state: State<'_, AppState>, id: String, url: String) -> Res<()> {
    api::refresh_url(&state.manager, &id, &url).await
}

/// ODM and its browser helper, as registered (an AppImage's lasting paths, see
/// `registration::stable_paths`).
fn exe_paths(state: &AppState) -> Res<(PathBuf, PathBuf)> {
    odm_appcore::registration::current_paths(&state.paths.data_dir)
        .map_err(|_| "ODM could not find its own location.".into())
}

fn current_status(state: &AppState, host: &std::path::Path) -> IntegrationStatus {
    integration::status(
        host,
        state.pipe_running.load(Ordering::SeqCst),
        &state.contact,
    )
}

#[tauri::command]
pub fn integration_status(state: State<'_, AppState>) -> Res<IntegrationStatus> {
    let (_, host) = exe_paths(&state)?;
    Ok(current_status(&state, &host))
}

#[tauri::command]
pub async fn integration_test(state: State<'_, AppState>) -> Res<String> {
    let (_, host) = exe_paths(&state)?;
    tauri::async_runtime::spawn_blocking(move || integration::self_test(&host))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn integration_repair(state: State<'_, AppState>) -> Res<IntegrationStatus> {
    let (app, host) = exe_paths(&state)?;
    let h = host.clone();
    tauri::async_runtime::spawn_blocking(move || integration::repair(&h, &app))
        .await
        .map_err(|e| e.to_string())??;
    Ok(current_status(&state, &host))
}

/// Asks the browser extension to reload itself from ODM's folder at its next check-in.
#[tauri::command]
pub fn update_extension(state: State<'_, AppState>) {
    state.contact.request_reload();
}

#[tauri::command]
pub fn open_extension_folder(app: AppHandle, kind: String) -> Res<()> {
    let sub = match kind.as_str() {
        "chromium" | "firefox" => kind.as_str(),
        _ => return Err("Unknown browser type.".into()),
    };
    let dir = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("extension")
        .join(sub);
    if !dir.is_dir() {
        return Err("The extension files are not included in this copy of ODM.".into());
    }
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

/// Opens the browser on its extensions page (`chrome://extensions` and the like).
#[tauri::command]
pub async fn open_browser_extensions_page(browser: String) -> Res<()> {
    tauri::async_runtime::spawn_blocking(move || {
        odm_appcore::browsers::open_extensions_page(&browser)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Opens a store listing (Chrome Web Store, Edge Add-ons, AMO) in the chosen browser.
#[tauri::command]
pub async fn open_store_page(browser: String, url: String) -> Res<()> {
    tauri::async_runtime::spawn_blocking(move || {
        odm_appcore::browsers::open_store_page(&browser, &url)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Store listings of the extension; null entries are not published yet.
#[tauri::command]
pub fn store_links() -> odm_core::ids::StoreLinks {
    odm_core::ids::store_links()
}

#[tauri::command]
pub async fn tools_status(state: State<'_, AppState>) -> Res<ToolsStatus> {
    let cfg = state.settings.lock().unwrap().to_engine_config();
    tauri::async_runtime::spawn_blocking(move || tools::status(&cfg))
        .await
        .map_err(|e| e.to_string())
}

/// For the New download dialog: whether `name` is taken in `dir` (on disk or by `others`, the
/// names of the other downloads going there), and a free name if it is.
#[tauri::command]
pub fn name_check(
    dir: String,
    name: String,
    others: Vec<String>,
) -> odm_appcore::duplicates::NameCheck {
    odm_appcore::duplicates::check_name(std::path::Path::new(&dir), &name, &others)
}

/// A waiting file's size from its server, for the dialog's "Later"; null when it can't be known yet.
#[tauri::command]
pub async fn measure_download(state: State<'_, AppState>, id: String) -> Res<Option<u64>> {
    let cfg = state.settings.lock().unwrap().to_engine_config();
    Ok(odm_appcore::duplicates::measure(&state.manager, &cfg, &id).await)
}

/// Free bytes on the drive that holds `dir`; null when the system can't say.
#[tauri::command]
pub fn free_space(dir: String) -> Option<u64> {
    odm_appcore::duplicates::free_space(std::path::Path::new(&dir))
}

/// The tools in ODM's own folder that have something newer ("FFmpeg", "yt-dlp", "Deno"), empty
/// when they're current. Asks GitHub, so an error means it couldn't check.
#[tauri::command]
pub async fn tools_outdated(state: State<'_, AppState>) -> Res<Vec<String>> {
    let cfg = state.settings.lock().unwrap().to_engine_config();
    let proxy = cfg.proxy.clone();
    let status = tauri::async_runtime::spawn_blocking(move || tools::status(&cfg))
        .await
        .map_err(|e| e.to_string())?;
    let latest = tools::check_latest(&tools::http_client(&proxy)).await;
    if latest.ytdlp.is_none() && latest.deno.is_none() {
        return Err("ODM couldn't check for newer video tools.".into());
    }
    Ok(tools::outdated(&status, &latest, tools::today())
        .into_iter()
        .map(String::from)
        .collect())
}

/// Downloads FFmpeg, yt-dlp and Deno (Linux: yt-dlp) into ODM's tools folder, reporting progress as
/// `UiEvent::ToolsProgress`. Resolves with the versions found afterwards.
#[tauri::command]
pub async fn tools_install(app: AppHandle, state: State<'_, AppState>) -> Res<ToolsStatus> {
    if state.tools_busy.swap(true, Ordering::SeqCst) {
        return Err("The video tools are already being downloaded.".into());
    }
    let dir = state.paths.tools_dir.clone();
    let cfg = state.settings.lock().unwrap().to_engine_config();
    let proxy = cfg.proxy.clone();
    let progress_app = app.clone();
    let installed = tauri::async_runtime::spawn(async move {
        let on_progress = move |stage: &str, done: u64, total: u64| {
            let ev = UiEvent::ToolsProgress {
                stage: stage.to_string(),
                done,
                total,
            };
            if let Err(e) = progress_app.emit(crate::EVENT, &ev) {
                tracing::warn!("could not send tools progress to the window: {e}");
            }
        };
        let result = tools::install(
            &dir,
            &tools::http_client(&proxy),
            &ToolSources::default(),
            &on_progress,
        )
        .await;
        match result {
            Ok(()) => tauri::async_runtime::spawn_blocking(move || tools::status(&cfg))
                .await
                .map_err(|e| e.to_string()),
            Err(e) => Err(e),
        }
    })
    .await;
    state.tools_busy.store(false, Ordering::SeqCst);
    match installed {
        Ok(r) => r,
        Err(e) => Err(e.to_string()),
    }
}
