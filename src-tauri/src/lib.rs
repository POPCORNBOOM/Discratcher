//! Tauri shell: thin commands over disc-core. Long jobs run on blocking threads and report
//! through events, so the window stays live.

mod community;
mod depth_model;
mod mcp;
mod store;

use disc_core::artwork::{self, ArtworkAnalysis};
use disc_core::calib::disc_check::{self, DiscCheck, DiscKind};
use disc_core::calib::ladder::{self, CalibrationResult, LadderConfig};
use disc_core::drive::session::{self, Drives, Seen, Session};
use disc_core::iso9660;
use disc_core::media::Media;
use disc_core::preset::DiscGeometryPreset;
use disc_core::say;
use disc_core::spiral::Spiral;
use disc_core::words::{self, detail, internal, unread, unwritten};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Default)]
struct Studio {
    cancel: Arc<AtomicBool>,
}

/// The page's language, for what is said from here: sent when it opens and when it changes.
#[tauri::command]
fn set_words(all: std::collections::HashMap<String, String>) {
    words::set(all);
}

fn data_file(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(internal)?;
    std::fs::create_dir_all(&dir).map_err(unwritten(&dir))?;
    Ok(dir.join(name))
}

fn presets_path(app: &AppHandle) -> Result<PathBuf, String> {
    data_file(app, "presets.json")
}

type Presets = store::List<DiscGeometryPreset>;

fn user_presets(app: &AppHandle) -> Result<Presets, String> {
    let kept = Presets::read(&presets_path(app)?)?;
    if let Some(aside) = &kept.aside {
        let _ = app.emit("app://calibrations-damaged", aside.to_string_lossy());
    }
    Ok(kept)
}

fn log_path(app: &AppHandle) -> Result<PathBuf, String> {
    data_file(app, "calibrations.json")
}

fn calibration_log(app: &AppHandle) -> Result<store::List<serde_json::Value>, String> {
    store::List::read(&log_path(app)?)
}

/// One calibration attempt, kept whatever its outcome; the rung timings can refit the ETA model.
#[tauri::command]
fn add_calibration_record(app: AppHandle, record: serde_json::Value) -> Result<(), String> {
    let mut log = calibration_log(&app)?;
    log.items.push(record);
    log.write(&log_path(&app)?)
}

/// Probing a drive costs tens of milliseconds, and the page asks every three
/// seconds, so it runs on a blocking thread rather than the UI one.
#[tauri::command]
async fn list_optical_drives(fresh: Option<bool>) -> Result<Drives, String> {
    // A disc the drive struggles to read answers drutil in seconds, so a poll reads the
    // one already known; only a user's refresh or the end of a job asks the drive again.
    blocking(move || Ok(session::look(fresh.unwrap_or(false)))).await
}

/// Waits until the drive knows its disc and gives the drives as they are then. An empty tray is
/// an answer at once, or after `empty_seconds` for a drive that may only not have found its disc yet.
#[tauri::command]
async fn settle_drive(app: AppHandle, state: State<'_, Studio>, drive_key: String, empty_seconds: Option<u64>) -> Result<Drives, String> {
    let cancel = fresh_cancel(&state);
    blocking(move || {
        let wait = &mut waiting(&app);
        Session::claim(&drive_key, &cancel)?.settle(Duration::from_secs(empty_seconds.unwrap_or(0)), &cancel, wait)?;
        Ok(session::known())
    })
    .await
}

/// Tells the page what the drive is being waited for, and for how many seconds it has been that.
fn waiting(app: &AppHandle) -> impl FnMut(Seen, Duration) + '_ {
    |seen, so_far| {
        let _ = app.emit("drive://waiting", (seen, so_far.as_secs()));
    }
}

#[tauri::command]
fn get_presets(app: AppHandle) -> Result<Vec<DiscGeometryPreset>, String> {
    let mut v = user_presets(&app)?;
    let changed = calibration_log(&app).is_ok_and(|log| correct_from_records(&mut v.items, &log.items));
    if changed {
        v.write(&presets_path(&app)?)?;
    }
    Ok(v.items)
}

/// Calibrations made before angle corrections were kept get one from the rungs their
/// record saved, so nobody has to measure again. A record belongs to a preset when its
/// geometry is the same to the bit; a disc the cubic already fits keeps no correction and
/// is simply looked at again next time, which costs milliseconds.
fn correct_from_records(presets: &mut [DiscGeometryPreset], log: &[serde_json::Value]) -> bool {
    use disc_core::calib::correction::{from_saved, SavedRung};
    let mut changed = false;
    for p in presets.iter_mut().filter(|p| p.angle_correction.is_empty()) {
        let same = |r: &serde_json::Value| {
            let g = &r["preset"];
            let f = |k: &str| g[k].as_f64();
            f("innerRadiusMm") == Some(p.inner_radius_mm)
                && f("pitchLinear") == Some(p.pitch_linear)
                && f("pitchQuadratic") == Some(p.pitch_quadratic)
                && f("pitchCubic") == Some(p.pitch_cubic)
                && g["totalSectors"].as_u64() == Some(p.total_sectors as u64)
        };
        let Some(record) = log.iter().find(|r| same(r)) else { continue };
        let Some(points) = record["points"].as_array() else { continue };
        let rungs: Vec<SavedRung> = points
            .iter()
            .filter_map(|q| Some(SavedRung { lba: q["lba"].as_u64()? as u32, phase_deg: q["phaseDeg"].as_f64()?, sigma_deg: q["sigmaDeg"].as_f64()? }))
            .collect();
        if let Some(fit) = from_saved(p, &rungs) {
            p.angle_correction = fit.knots;
            p.rms_residual_deg = fit.rms_deg;
            changed = true;
        }
    }
    changed
}

#[tauri::command]
fn save_preset(app: AppHandle, preset: DiscGeometryPreset) -> Result<(), String> {
    // Downloaded presets arrive from outside: unusable geometry stops here.
    Spiral::new(preset.spiral_params())?;
    disc_core::calib::correction::check(&preset.angle_correction)?;
    let mut v = user_presets(&app)?;
    match v.items.iter_mut().find(|p| p.id == preset.id) {
        Some(p) => *p = preset,
        None => v.items.push(preset),
    }
    v.write(&presets_path(&app)?)
}

/// One calibration, written where the user points, so it can be carried to another machine.
#[tauri::command]
fn export_preset(path: String, preset: DiscGeometryPreset) -> Result<(), String> {
    let text = serde_json::to_vec_pretty(&preset).map_err(internal)?;
    store::write_atomic(Path::new(&path), &text)
}

/// A DVD calibration as a DiscImageStudio preset. Returns the degrees left out because
/// DiscImageStudio keeps no angle correction.
#[tauri::command]
fn export_dis_preset(path: String, preset: DiscGeometryPreset, name: String) -> Result<f64, String> {
    let out = disc_core::preset::to_dis(&preset, &name)?;
    store::write_atomic(Path::new(&path), out.json.as_bytes())?;
    Ok(out.dropped_deg)
}

/// Calibrations in a JSON file from Discratcher or DiscImageStudio, not saved yet.
#[tauri::command]
fn read_preset_file(path: String) -> Result<Vec<disc_core::preset::ImportedPreset>, String> {
    // A file that is not text holds no calibration either, and is told so.
    let bytes = std::fs::read(&path).map_err(unread(&path))?;
    disc_core::preset::parse_imported(&String::from_utf8_lossy(&bytes))
}

/// Typed geometry, checked and with its base pitch worked out.
#[tauri::command]
fn complete_preset(preset: DiscGeometryPreset) -> Result<DiscGeometryPreset, String> {
    disc_core::preset::complete(preset)
}

#[tauri::command]
fn delete_preset(app: AppHandle, id: String) -> Result<(), String> {
    let mut v = user_presets(&app)?;
    v.items.retain(|p| p.id != id);
    v.write(&presets_path(&app)?)
}

#[tauri::command]
fn cancel_job(state: State<Studio>) {
    state.cancel.store(true, Ordering::Relaxed);
}

fn fresh_cancel(state: &State<Studio>) -> Arc<AtomicBool> {
    state.cancel.store(false, Ordering::Relaxed);
    state.cancel.clone()
}

/// How long quitting waits for a job to release the drive. A timed read gives up after 30 s,
/// but the ladder checks for cancel between reads, which take milliseconds.
const RELEASE_WAIT: Duration = Duration::from_secs(30);

/// The designer holds changes not yet saved: closing the window or quitting asks the page first.
static UNSAVED: AtomicBool = AtomicBool::new(false);

/// Ask the page whether to let unsaved changes go; true when the close or quit was held for it.
fn hold_for_unsaved(app: &AppHandle) -> bool {
    if !UNSAVED.load(Ordering::SeqCst) {
        return false;
    }
    let _ = app.emit("app://confirm-quit", ());
    true
}

/// The page tells whether the designer has unsaved changes.
#[tauri::command]
fn set_unsaved(unsaved: bool) {
    UNSAVED.store(unsaved, Ordering::SeqCst);
}

/// Quit after the page has dealt with unsaved changes.
#[tauri::command]
fn quit_app(app: AppHandle) {
    UNSAVED.store(false, Ordering::SeqCst);
    app.exit(0);
}

/// The app is on its way out: work the user cannot stop does not go on either.
static QUITTING: AtomicBool = AtomicBool::new(false);
/// Quitting has waited for the drive as long as it will.
static RELEASED: AtomicBool = AtomicBool::new(false);

/// Quitting while a job holds the drive would leave the drive held and the disc unmounted:
/// the tray then will not open until the drive is replugged. So the job is cancelled, the
/// window goes away at once, and the app exits once the drive is let go.
fn release_then_exit(app: &AppHandle) -> bool {
    let state = app.state::<Studio>();
    if !session::working() || RELEASED.load(Ordering::SeqCst) {
        return false;
    }
    state.cancel.store(true, Ordering::Relaxed);
    QUITTING.store(true, Ordering::Relaxed);
    for w in app.webview_windows().values() {
        let _ = w.hide();
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let began = std::time::Instant::now();
        while session::working() && began.elapsed() < RELEASE_WAIT {
            std::thread::sleep(Duration::from_millis(50));
        }
        // Counted as released from here on, so the exit this asks for goes through.
        RELEASED.store(true, Ordering::SeqCst);
        app.exit(0);
    });
    true
}

pub(crate) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(internal)?
}

fn iso_cache_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = cache_root(app)?.join("burn");
    std::fs::create_dir_all(&dir).map_err(unwritten(&dir))?;
    Ok(dir)
}

const TEMP_DIR_FILE: &str = "temp-dir.json";
/// Made inside the folder chosen in settings, so that only our own files are ever put in it.
const TEMP_SUBDIR: &str = "Discratcher";

/// The system's folder for the app's working files.
fn default_cache(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_cache_dir().map_err(internal)
}

/// The folder chosen in settings, if any.
fn chosen_temp(app: &AppHandle) -> Option<PathBuf> {
    let bytes = std::fs::read(data_file(app, TEMP_DIR_FILE).ok()?).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    v.get("path")?.as_str().filter(|p| !p.is_empty()).map(PathBuf::from)
}

/// Where the app keeps the images and files it makes between steps: the chosen folder when it
/// is there, else the system's. A chosen folder that has gone away (a drive taken off) is not
/// made again.
pub(crate) fn cache_root(app: &AppHandle) -> Result<PathBuf, String> {
    match chosen_temp(app) {
        Some(p) if p.is_dir() => Ok(p.join(TEMP_SUBDIR)),
        _ => default_cache(app),
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TempDirInfo {
    /// Where files are put now.
    path: String,
    /// A folder was chosen in settings.
    custom: bool,
    /// It was, but it is gone, so the system's is used.
    missing: bool,
}

fn temp_dir_info_of(app: &AppHandle) -> Result<TempDirInfo, String> {
    let chosen = chosen_temp(app);
    Ok(TempDirInfo {
        path: cache_root(app)?.to_string_lossy().into_owned(),
        custom: chosen.is_some(),
        missing: chosen.is_some_and(|p| !p.is_dir()),
    })
}

#[tauri::command]
fn temp_dir_info(app: AppHandle) -> Result<TempDirInfo, String> {
    temp_dir_info_of(&app)
}

/// Choose the folder for working files, or with None go back to the system's. Files already
/// made stay where they are.
#[tauri::command]
fn set_temp_dir(app: AppHandle, path: Option<String>) -> Result<TempDirInfo, String> {
    let file = data_file(&app, TEMP_DIR_FILE)?;
    match path.filter(|p| !p.is_empty()) {
        Some(p) => {
            let chosen = PathBuf::from(&p);
            if !chosen.is_dir() {
                return Err(unread(&chosen)(std::io::ErrorKind::NotFound.into()));
            }
            let ours = chosen.join(TEMP_SUBDIR);
            std::fs::create_dir_all(&ours).map_err(unwritten(&chosen))?;
            let probe = ours.join(".write-test");
            std::fs::write(&probe, b"").map_err(unwritten(&chosen))?;
            let _ = std::fs::remove_file(probe);
            store::write_atomic(&file, &serde_json::to_vec_pretty(&serde_json::json!({ "path": p })).map_err(internal)?)?;
        }
        None => match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(unwritten(&file)(e)),
            _ => {}
        },
    }
    temp_dir_info_of(&app)
}

/// Where a full-disc image lives between composing and burning.
#[tauri::command]
fn cache_iso_path(app: AppHandle, name: String) -> Result<String, String> {
    let file = Path::new(&name).file_name().ok_or_else(|| internal(&name))?;
    Ok(iso_cache_dir(&app)?.join(file).to_string_lossy().into_owned())
}

/// A 4.7 GB leftover is worth removing, but only ever from our own cache folder.
#[tauri::command]
fn remove_cached_iso(app: AppHandle, path: String) -> Result<(), String> {
    let path = PathBuf::from(path);
    // An image made before the folder was changed is still ours to remove.
    let ours = [iso_cache_dir(&app)?, default_cache(&app)?.join("burn")];
    if !path.parent().is_some_and(|d| ours.iter().any(|o| o == d)) {
        return Err(internal(path.display()));
    }
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(unwritten(&path)(e)),
        _ => Ok(()),
    }
}

#[tauri::command]
async fn generate_calibration_iso(app: AppHandle, output_path: String, total_sectors: u32) -> Result<(), String> {
    // The size comes from the blank disc in the drive (`OpticalDriveInfo::image_sectors`).
    if total_sectors == 0 {
        return Err(say!("drive.noDisc"));
    }
    blocking(move || {
        iso9660::generate_calibration_iso(Path::new(&output_path), total_sectors, &|p| {
            let _ = app.emit("compose://progress", p);
        })
    })
    .await
}

/// The disc family, as the drive settled on it.
fn media_of(s: &Session) -> Result<Media, String> {
    let media_type = &s.drive.media_type;
    Media::of_type(media_type).ok_or_else(|| if s.drive.media_present { say!("drive.unsupported", type = media_type) } else { say!("drive.noDisc") })
}

#[tauri::command]
async fn start_calibration(
    app: AppHandle,
    state: State<'_, Studio>,
    drive_key: String,
    max_targets: usize,
    reps: usize,
    range_pct: (f64, f64),
) -> Result<CalibrationResult, String> {
    let cancel = fresh_cancel(&state);
    blocking(move || {
        let s = Session::begin(&drive_key, &cancel, &mut waiting(&app))?;
        let media = media_of(&s)?;
        let mut d = s.open_timed()?;
        let image_sectors = if media == Media::Cd { disc_check::calibration_sectors(d.as_mut()) } else { None };
        let cfg = LadderConfig { max_targets, reps, range_pct, media, image_sectors, ..Default::default() };
        let a = app.clone();
        ladder::run_ladder_with_diag(
            d.as_mut(),
            &cfg,
            &cancel,
            &mut |e| {
                let _ = a.emit("calib://rung-progress", e);
            },
            &mut |m| {
                let _ = app.emit("calib://status", m);
            },
            &mut |e| {
                let _ = a.emit("calib://diag", e);
            },
        )
        .map(|mut r| {
            r.preset.measured_with = app_version();
            r
        })
    })
    .await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemInfo {
    os: String,
    arch: String,
    /// The system and its major version, such as `Windows 11`.
    system: String,
    app_version: String,
}

/// This version; a development build says so, being neither the release of that number nor the next.
fn app_version() -> String {
    let v = env!("CARGO_PKG_VERSION");
    if cfg!(debug_assertions) { format!("{v}-dev") } else { v.into() }
}

/// The system's name and major version: enough to tell setups apart, and nothing about this machine.
#[cfg(target_os = "windows")]
fn system_name() -> String {
    let v = windows_version::OsVersion::current();
    // Windows 11 still calls itself 10.0; its builds start at 22000.
    if v.major == 10 && v.build >= 22_000 { "Windows 11".into() } else { format!("Windows {}", v.major) }
}

#[cfg(target_os = "macos")]
fn system_name() -> String {
    let out = std::process::Command::new("/usr/bin/sw_vers").arg("-productVersion").output();
    let version = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    format!("macOS {}", version.trim().split('.').next().unwrap_or_default()).trim_end().into()
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn system_name() -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let field = |key: &str| release.lines().find_map(|l| l.strip_prefix(key)).map(|v| v.trim_matches('"').to_string()).unwrap_or_default();
    let (name, version) = (field("NAME="), field("VERSION_ID="));
    if name.is_empty() { "Linux".into() } else { format!("{name} {version}").trim_end().into() }
}

/// This version and what it runs on, for issue reports and burn records.
#[tauri::command]
fn system_info() -> SystemInfo {
    SystemInfo { os: std::env::consts::OS.into(), arch: std::env::consts::ARCH.into(), system: system_name(), app_version: app_version() }
}

/// The in-memory trace of recent low-level steps, for issue reports.
#[tauri::command]
fn recent_trace() -> Vec<String> {
    disc_core::trace::recent_trace()
}

/// Language files people made or were given, from the `locales` folder next to the app's
/// data. The page reads them: this only lists the folder and hands back what each file says.
#[derive(serde::Serialize)]
struct UserLocales {
    dir: String,
    files: Vec<UserLocaleFile>,
    /// Files that could not be read, each with why.
    problems: Vec<String>,
}

#[derive(serde::Serialize)]
struct UserLocaleFile {
    name: String,
    content: String,
}

/// Interface text is small: a file larger than this is not a language file.
const MAX_LOCALE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_LOCALE_FILES: usize = 64;

/// The starting point for a translation, kept in the folder and written again on every read
/// so it always holds every string. Its name starts with `_`, so it is never offered as a
/// language itself: people copy it and translate the copy.
const LOCALE_TEMPLATE: &str = "_template.json";

#[tauri::command]
fn user_locales(app: AppHandle, template: String) -> Result<UserLocales, String> {
    let dir = app.path().app_data_dir().map_err(internal)?.join("locales");
    // Made at once, so there is a folder to open and drop files into.
    std::fs::create_dir_all(&dir).map_err(unwritten(&dir))?;
    let mut problems = Vec::new();
    if let Err(e) = store::write_atomic(&dir.join(LOCALE_TEMPLATE), template.as_bytes()) {
        problems.push(format!("{LOCALE_TEMPLATE}: {}", detail(&e)));
    }
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .map_err(unread(&dir))?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".json") && n.len() > 5 && !n.starts_with('_'))
        .collect();
    names.sort();
    if names.len() > MAX_LOCALE_FILES {
        problems.push(format!("only the first {MAX_LOCALE_FILES} files are read"));
        names.truncate(MAX_LOCALE_FILES);
    }
    let mut files = Vec::new();
    for name in names {
        let path = dir.join(&name);
        match std::fs::metadata(&path) {
            Ok(m) if m.len() > MAX_LOCALE_BYTES => problems.push(format!("{name}: too large")),
            _ => match std::fs::read_to_string(&path) {
                Ok(content) => files.push(UserLocaleFile { name, content }),
                Err(e) => problems.push(format!("{name}: {e}")),
            },
        }
    }
    Ok(UserLocales { dir: dir.to_string_lossy().into_owned(), files, problems })
}

/// Opens the tray. Writes nothing.
#[tauri::command]
async fn eject_disc(drive_key: String) -> Result<(), String> {
    blocking(move || Session::claim(&drive_key, &QUITTING)?.eject()).await
}

/// What the drive holds, for deciding whether calibrating starts with a burn.
#[tauri::command]
async fn inspect_disc(drive_key: String) -> Result<DiscKind, String> {
    blocking(move || Ok(disc_check::inspect(&Session::begin(&drive_key, &QUITTING, &mut |_, _| {})?))).await
}

/// Waits for the disc just burned to read again and says what it holds. Only reads.
#[tauri::command]
async fn inspect_burned_disc(app: AppHandle, state: State<'_, Studio>, drive_key: String) -> Result<DiscKind, String> {
    let cancel = fresh_cancel(&state);
    blocking(move || {
        let wait = &mut waiting(&app);
        Session::claim(&drive_key, &cancel)?.burned(&cancel, wait)
    })
    .await
}

/// Reads a burned calibration disc back before it is timed. Only reads.
#[tauri::command]
async fn check_calibration_disc(app: AppHandle, state: State<'_, Studio>, drive_key: String) -> Result<DiscCheck, String> {
    let cancel = fresh_cancel(&state);
    blocking(move || {
        let s = Session::begin(&drive_key, &cancel, &mut waiting(&app))?;
        let media = media_of(&s)?;
        let mut d = s.open_timed()?;
        disc_check::check_calibration_disc(d.as_mut(), media, &cancel, &mut |p| {
            let _ = app.emit("calib://check", p);
        })
    })
    .await
}

/// Pictures read at once: each is held whole in memory, and dozens can be asked for together.
static READING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

#[tauri::command]
async fn analyze_artwork(image_path: String) -> Result<ArtworkAnalysis, String> {
    let _turn = READING.acquire().await.map_err(internal)?;
    blocking(move || artwork::analyze(Path::new(&image_path))).await
}

/// Load a 3D mesh (OBJ / glTF / GLB or `builtin:star`) into a normalized, size-limited binary
/// buffer for the 3D scene editor viewport, with UVs, groups and base-colour materials/textures.
#[tauri::command]
async fn holo_load_mesh(path: String) -> Result<tauri::ipc::Response, String> {
    blocking(move || {
        let mesh = disc_core::holo::model3d::load_mesh_or_builtin(&path)?;
        disc_core::holo::model3d::mesh_to_display_bytes(&mesh)
    })
    .await
    .map(tauri::ipc::Response::new)
}

fn solved_scene(
    scene: &disc_core::holo::model3d::Scene,
    options: &disc_core::holo::turntable::Options,
    preset: &DiscGeometryPreset,
    told: disc_core::holo::turntable::Told<'_>,
) -> Result<disc_core::holo::turntable::Solution, String> {
    use disc_core::holo::{design, turntable};
    static LAST: Mutex<Option<(String, turntable::Solution)>> = Mutex::new(None);
    // A cache hit here bypasses the per-asset modification checks in the solver.
    let modified: Vec<_> = scene.paths().map(|path| std::fs::metadata(path).and_then(|m| m.modified()).ok()).collect();
    let key = serde_json::to_string(&(scene, options, preset, modified)).map_err(internal)?;
    if let Some((k, v)) = LAST.lock().unwrap().as_ref() {
        if *k == key {
            return Ok(v.clone());
        }
    }
    let shared = design::codebook_for(scene, preset);
    // The picture is solved outside the data ring. A file gone missing shows when burning,
    // not as a preview that stops working.
    let planned = disc_core::holo::data_area::plan_scene(scene, preset, disc_core::drive::standard_image_sectors(preset.media, preset.mini())).ok().flatten();
    let drawn = disc_core::holo::data_area::picture_preset(preset, planned.as_ref());
    let s = turntable::solve_telling(scene, options, &shared.0, &shared.1, &drawn, told)?;
    *LAST.lock().unwrap() = Some((key, s.clone()));
    Ok(s)
}

#[test]
fn solved_scene_reloads_an_edited_model() {
    use disc_core::holo::{model3d::Scene, turntable::Options};
    use std::fs;
    use std::io::Write;
    use std::time::Duration;

    let path = std::env::temp_dir().join(format!("discratcher-model-{}.obj", std::process::id()));
    let scene: Scene = serde_json::from_value(serde_json::json!({
        "version": 4, "positions": [{"id": "p", "phiDeg": 0, "items": [{
            "kind": "model", "id": "m", "name": "m", "path": path,
            "positionMm": [0, 40, 0], "rotationDeg": [0, 0, 0], "scaleMm": 20
        }]}]
    })).unwrap();
    let opts = Options { grid: 64, ..Default::default() };
    let preset = disc_core::preset::reference_preset();
    let solve = || solved_scene(&scene, &opts, &preset, &|_| {}).unwrap().solved;
    let mut file = fs::File::create_new(&path).unwrap();
    file.write_all(b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    drop(file);
    let first = solve();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, "v 0 0 0\nv 1 0 0\nv 1 1 0\nf 1 2 3\n").unwrap();
    // Make the edit visible even on filesystems with coarse timestamps.
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(modified + Duration::from_secs(4)).unwrap();
    drop(file);
    let edited = solve();
    fs::remove_file(&path).unwrap();
    assert!(first.weights != edited.weights);
}

/// How much the design's files take and where its data ring ends.
#[tauri::command]
async fn holo_data_area(data: disc_core::holo::data_area::DataArea, preset: DiscGeometryPreset) -> Result<Option<disc_core::holo::data_area::DataSummary>, String> {
    blocking(move || {
        let image_sectors = disc_core::drive::standard_image_sectors(preset.media, preset.mini());
        Ok(disc_core::holo::data_area::plan(&data, &preset, image_sectors, disc_core::iso9660::HOLO_VOLUME)?.map(|p| p.summary))
    })
    .await
}

/// Whether a scene reads as one: a change an assistant makes is tried here before it is shown.
#[tauri::command]
fn scene_check(scene: disc_core::holo::model3d::Scene) {
    drop(scene);
}

/// The solved scene's weights, for the page to draw on the graphics card.
#[tauri::command]
async fn holo_scene_weights(
    app: AppHandle,
    scene: disc_core::holo::model3d::Scene,
    options: disc_core::holo::turntable::Options,
    preset: DiscGeometryPreset,
) -> Result<tauri::ipc::Response, String> {
    blocking(move || {
        let s = solved_scene(&scene, &options, &preset, &|share| {
            // With the look it is about: what is told late must not count for the next one.
            let _ = app.emit("solve://progress", (options.stride, share));
        })?;
        // Pictures are drawn at the solve grid's size, so a long edge of 1024 is plenty.
        let flat = if s.flat.pictures.is_empty() {
            vec![]
        } else {
            let tone = disc_core::carver::Tone::from_duty(options.max_dark_duty_cycle);
            disc_core::holo::flat::Flat::load(s.flat.clone(), &scene, Some(1024))?.preview_layer(tone)
        };
        Ok(tauri::ipc::Response::new(disc_core::holo::turntable::weight_layers(&s.solved, &flat)))
    })
    .await
}

/// Works out what the hologram designer needs for discs like this ahead of time: the
/// codebook takes seconds, which would otherwise come out of the first preview.
#[tauri::command]
async fn holo_prepare(preset: DiscGeometryPreset) -> Result<(), String> {
    blocking(move || {
        // The codebook too: they are on its scale.
        disc_core::holo::design::carve_looks(preset.media, preset.bit_um());
        Ok(())
    })
    .await
}

/// What each sequence looks like by angle, for the page to draw on the graphics card; with
/// `dead_zone_carriers`, the codebook a design that asks for them is solved with.
#[tauri::command]
async fn holo_response_tables(preset: DiscGeometryPreset, dead_zone_carriers: Option<bool>) -> Result<tauri::ipc::Response, String> {
    blocking(move || {
        let shared = disc_core::holo::design::book(preset.media, preset.bit_um(), dead_zone_carriers.unwrap_or(false));
        let carve = disc_core::holo::design::carve_looks(preset.media, preset.bit_um());
        Ok(tauri::ipc::Response::new(disc_core::holo::turntable::response_tables(&shared.1, &carve, preset.base_pitch_um)))
    })
    .await
}

#[tauri::command]
async fn holo_build_scene_iso(
    app: AppHandle,
    state: State<'_, Studio>,
    scene: disc_core::holo::model3d::Scene,
    options: disc_core::holo::turntable::Options,
    preset: DiscGeometryPreset,
    output_iso_path: String,
    image: disc_core::drive::ImageFor,
) -> Result<disc_core::holo::design::DesignSummary, String> {
    let cancel = fresh_cancel(&state);
    blocking(move || {
        let image_sectors = image.sectors(preset.media, preset.mini())?;
        let s = solved_scene(&scene, &options, &preset, &|_| {})?;
        let shared = disc_core::holo::design::codebook_for(&scene, &preset);
        // Flat pictures at full size.
        let flat = if s.flat.pictures.is_empty() { None } else { Some(disc_core::holo::flat::Flat::load(s.flat.clone(), &scene, None)?) };
        let tone = disc_core::carver::Tone::from_duty(options.max_dark_duty_cycle);
        let data = disc_core::holo::data_area::plan_scene(&scene, &preset, image_sectors)?;
        disc_core::holo::design::build_iso(&preset, image_sectors, &shared.0, &s.solved, flat.as_ref().map(|f| (f, tone)), data.as_ref(), &output_iso_path, &cancel, &|p| {
            let _ = app.emit("compose://progress", p);
        })
    })
    .await
}

/// Inspect a target folder before saving a design into it.
#[tauri::command]
async fn design_folder_state(dir: String) -> Result<disc_core::holo::project::FolderState, String> {
    blocking(move || disc_core::holo::project::folder_state(Path::new(&dir))).await
}

/// Save a design into its folder, bringing every file it uses inside. Returns the scene with its
/// paths pointing at those copies.
#[tauri::command]
async fn design_save(app: AppHandle, dir: String, scene: disc_core::holo::model3d::Scene) -> Result<disc_core::holo::model3d::Scene, String> {
    let recents = recents_path(&app)?;
    blocking(move || {
        let saved = disc_core::holo::project::save(Path::new(&dir), &scene)?;
        // The list is a convenience: a failure to update it never fails the save.
        let _ = disc_core::holo::project::remember_recent(&recents, Path::new(&dir));
        Ok(saved)
    })
    .await
}

fn recents_path(app: &AppHandle) -> Result<PathBuf, String> {
    data_file(app, "recent-designs.json")
}

/// The designs opened or saved before, newest first, each marked found or not.
#[tauri::command]
async fn design_recents(app: AppHandle) -> Result<Vec<disc_core::holo::project::Recent>, String> {
    let file = recents_path(&app)?;
    blocking(move || Ok(disc_core::holo::project::recents(&file))).await
}

/// Take a design off the list, leaving its folder alone.
#[tauri::command]
async fn design_forget_recent(app: AppHandle, dir: String) -> Result<Vec<disc_core::holo::project::Recent>, String> {
    let file = recents_path(&app)?;
    blocking(move || disc_core::holo::project::forget_recent(&file, &dir)).await
}

/// Point a design on the list that has moved at the folder it is in now.
#[tauri::command]
async fn design_relocate_recent(app: AppHandle, old: String, dir: String) -> Result<Vec<disc_core::holo::project::Recent>, String> {
    let file = recents_path(&app)?;
    blocking(move || disc_core::holo::project::relocate_recent(&file, &old, Path::new(&dir))).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenedDesign {
    /// As written, of whatever version; the page brings it up to date.
    pub(crate) scene: serde_json::Value,
    /// The design's folder; none for a scene file from before designs were folders.
    dir: Option<String>,
    /// Its thumbnails are of it as it is, so they need not be made again.
    thumbs_current: bool,
}

/// Open a design folder, its `design.json`, or an older scene file.
#[tauri::command]
async fn design_open(app: AppHandle, path: String) -> Result<OpenedDesign, String> {
    let recents = recents_path(&app)?;
    blocking(move || {
        let (scene, dir) = disc_core::holo::project::open(Path::new(&path))?;
        if let Some(d) = &dir {
            let _ = disc_core::holo::project::remember_recent(&recents, d);
        }
        let thumbs_current = dir.as_deref().is_some_and(disc_core::holo::project::thumbs_current);
        Ok(OpenedDesign { scene, dir: dir.map(|d| d.to_string_lossy().into()), thumbs_current })
    })
    .await
}

/// Rename a design's folder within its parent, refusing if the new name is taken. Returns the
/// new path, and the recent list follows the design there.
#[tauri::command]
async fn design_rename(app: AppHandle, dir: String, name: String) -> Result<String, String> {
    let recents = recents_path(&app)?;
    blocking(move || {
        let old = Path::new(&dir);
        // The list holds canonical paths.
        let key = old.canonicalize().unwrap_or_else(|_| old.to_path_buf()).to_string_lossy().into_owned();
        let new = disc_core::holo::project::rename_design(old, &name)?;
        let _ = disc_core::holo::project::relocate_recent(&recents, &key, &new);
        Ok(new.to_string_lossy().into_owned())
    })
    .await
}

pub(crate) fn templates_root(app: &AppHandle) -> Result<PathBuf, String> {
    data_file(app, "templates")
}

/// The templates on this machine, saved here or downloaded from the library, by name.
#[tauri::command]
async fn design_templates(app: AppHandle) -> Result<Vec<disc_core::holo::project::TemplateInfo>, String> {
    let root = templates_root(&app)?;
    blocking(move || Ok(disc_core::holo::project::list_templates(&root))).await
}

/// Save a design, files and all, as a template named `name`, replacing one of that name.
#[tauri::command]
async fn design_template_save(app: AppHandle, name: String, scene: disc_core::holo::model3d::Scene) -> Result<(), String> {
    let root = templates_root(&app)?;
    blocking(move || disc_core::holo::project::save_template(&root, &name, &scene)).await
}

/// Delete a template and its files.
#[tauri::command]
async fn design_template_delete(app: AppHandle, name: String) -> Result<(), String> {
    let root = templates_root(&app)?;
    blocking(move || disc_core::holo::project::delete_template(&root, &name)).await
}

/// A picture data URL's bytes and file extension.
fn picture_of(data_url: &str) -> Result<(Vec<u8>, &'static str), String> {
    use base64::Engine;
    let (b64, ext) = [("data:image/png;base64,", "png"), ("data:image/jpeg;base64,", "jpg")]
        .iter()
        .find_map(|(head, ext)| Some((data_url.strip_prefix(head)?, *ext)))
        .ok_or_else(|| internal("not a picture data URL"))?;
    Ok((base64::engine::general_purpose::STANDARD.decode(b64).map_err(internal)?, ext))
}

/// A PNG data URL's bytes.
fn png_of(data_url: &str) -> Result<Vec<u8>, String> {
    match picture_of(data_url)? {
        (bytes, "png") => Ok(bytes),
        _ => Err(internal("not a PNG")),
    }
}

/// Keep a saved design's thumbnails, PNG data URLs, in its folder: as designed, and as seen when solved.
#[tauri::command]
async fn design_thumb_save(dir: String, png: String, seen: Option<String>) -> Result<(), String> {
    blocking(move || {
        let seen = seen.map(|s| png_of(&s)).transpose()?;
        disc_core::holo::project::save_thumb(Path::new(&dir), &png_of(&png)?, seen.as_deref())
    })
    .await
}

/// The contributor disc's lotus flower and leaf, made with tools/blender, and its picture of a wreath.
const THANKS_LOTUS: &[u8] = include_bytes!("../assets/thanks/lotus.obj");
const THANKS_LEAF: &[u8] = include_bytes!("../assets/thanks/lotus-leaf.obj");

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ThanksKit {
    picture: String,
    lotus: String,
    leaf: String,
}

/// Lay out the contributor disc's files where a new design takes them from: the two models and
/// `png`, its picture (a PNG data URL). Saving the design copies them into its folder.
#[tauri::command]
async fn thanks_kit(app: AppHandle, png: String) -> Result<ThanksKit, String> {
    let dir = cache_root(&app)?.join("thanks");
    blocking(move || {
        std::fs::create_dir_all(&dir).map_err(unwritten(&dir))?;
        let put = |name: &str, bytes: &[u8]| -> Result<String, String> {
            let at = dir.join(name);
            std::fs::write(&at, bytes).map_err(unwritten(&at))?;
            Ok(at.to_string_lossy().into_owned())
        };
        Ok(ThanksKit { picture: put("wreath.png", &png_of(&png)?)?, lotus: put("lotus.obj", THANKS_LOTUS)?, leaf: put("lotus-leaf.obj", THANKS_LEAF)? })
    })
    .await
}

/// A folder for pictures made here that a design takes until it is saved, which copies them into
/// its own. Ones not made or asked for again in a month are cleared away.
pub(crate) fn kept_dir(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    const KEEP: std::time::Duration = std::time::Duration::from_secs(30 * 24 * 3600);
    let dir = cache_root(app)?.join(name);
    std::fs::create_dir_all(&dir).map_err(unwritten(&dir))?;
    for old in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        if old.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > KEEP)) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    Ok(dir)
}

/// Keep a picture made on the page, a PNG or JPEG data URL, in the kept folder `folder`: named by
/// what it shows, so each has its own.
fn keep_picture(app: &AppHandle, folder: &str, stem: &str, data_url: &str) -> Result<String, String> {
    use std::hash::{Hash, Hasher};
    let (bytes, ext) = picture_of(data_url)?;
    let mut name = std::hash::DefaultHasher::new();
    bytes.hash(&mut name);
    let at = kept_dir(app, folder)?.join(format!("{stem}-{:016x}.{ext}", name.finish()));
    std::fs::write(&at, bytes).map_err(unwritten(&at))?;
    Ok(at.to_string_lossy().into_owned())
}

/// Keep the picture drawn from a text where the design takes it from.
#[tauri::command]
async fn text_picture_save(app: AppHandle, png: String) -> Result<String, String> {
    blocking(move || keep_picture(&app, "text", "text", &png)).await
}

/// Keep a frame taken from a video where the design takes it from.
#[tauri::command]
async fn frame_save(app: AppHandle, picture: String) -> Result<String, String> {
    blocking(move || keep_picture(&app, "frames", "video", &picture)).await
}

/// A model's frames as pictures, and where they lie: a layer's middle and size.
#[derive(serde::Serialize)]
struct ModelPictures {
    x: f64,
    y: f64,
    size: f64,
    width: u32,
    height: u32,
    frames: Vec<String>,
}

/// Every view of a model as a picture, kept where the design takes them from.
#[tauri::command]
async fn model_frames(app: AppHandle, object: disc_core::holo::model3d::SceneObject, preset: DiscGeometryPreset) -> Result<ModelPictures, String> {
    blocking(move || {
        use std::hash::{Hash, Hasher};
        let made = disc_core::holo::turntable::model_frames(&object, &preset)?.ok_or_else(|| say!("holo.copyEmpty"))?;
        let dir = kept_dir(&app, "frames")?;
        let mut set = std::hash::DefaultHasher::new();
        made.frames.iter().for_each(|f| f.as_raw().hash(&mut set));
        let set = set.finish();
        let put = |(k, f): (usize, &image::GrayAlphaImage)| {
            let at = dir.join(format!("model-{set:016x}-{:02}.png", k + 1));
            let mut png = std::io::Cursor::new(Vec::new());
            f.write_to(&mut png, image::ImageFormat::Png).map_err(internal)?;
            std::fs::write(&at, png.into_inner()).map_err(unwritten(&at))?;
            Ok(at.to_string_lossy().into_owned())
        };
        let (width, height) = made.frames[0].dimensions();
        let frames = made.frames.iter().enumerate().map(put).collect::<Result<_, String>>()?;
        Ok(ModelPictures { x: made.x, y: made.y, size: made.size, width, height, frames })
    })
    .await
}

/// A video is read whole into the page, which plays it to take frames from.
const MAX_VIDEO: u64 = 1 << 30;

#[tauri::command]
async fn read_video(path: String) -> Result<tauri::ipc::Response, String> {
    blocking(move || {
        let bytes = std::fs::metadata(&path).map_err(unread(&path))?.len();
        if bytes > MAX_VIDEO {
            return Err(say!("video.tooBig"));
        }
        std::fs::read(&path).map(tauri::ipc::Response::new).map_err(unread(&path))
    })
    .await
}

/// A picture of the design, no longer than `edge`, as a data URL: sharper than its thumbnail, for
/// a large render.
#[tauri::command]
async fn picture_url(image_path: String, edge: u32) -> Result<String, String> {
    blocking(move || {
        use base64::Engine;
        let (bytes, ext) = disc_core::depth::encode(disc_core::depth::open(Path::new(&image_path), edge.clamp(16, 8192))?)?;
        let kind = if ext == "jpg" { "jpeg" } else { ext };
        Ok(format!("data:image/{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
    })
    .await
}

/// Write a rendered picture, a PNG data URL, to the file the user picked.
#[tauri::command]
async fn render_save(path: String, png: String) -> Result<(), String> {
    blocking(move || std::fs::write(&path, png_of(&png)?).map_err(unwritten(&path))).await
}

/// A new folder for a render's frames, inside `parent` or, without one, among the app's working
/// files. An earlier one of the same name is left as it is.
#[tauri::command]
async fn render_folder(app: AppHandle, parent: Option<String>, name: String) -> Result<String, String> {
    blocking(move || {
        let root = match parent {
            Some(p) => PathBuf::from(p),
            None => cache_root(&app)?.join("renders"),
        };
        std::fs::create_dir_all(&root).map_err(unwritten(&root))?;
        fresh_folder(&root, &name).map(|p| p.to_string_lossy().into_owned())
    })
    .await
}

fn fresh_folder(root: &Path, name: &str) -> Result<PathBuf, String> {
    let plain: String = name.trim().chars().map(|c| if r#"/\:*?"<>|"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    let plain = if plain.trim_matches('.').is_empty() { "render".to_string() } else { plain };
    for n in 1..10_000 {
        let dir = root.join(if n == 1 { plain.clone() } else { format!("{plain} {n}") });
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(unwritten(&dir)(e)),
        }
    }
    Err(internal(format_args!("no free name for {plain}")))
}

#[cfg(test)]
#[test]
fn a_render_never_lands_in_an_earlier_ones_folder() {
    let root = std::env::temp_dir().join(format!("discratcher-renders-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let made: Vec<_> = ["a/b", "a/b", "..", "a/b"].iter().map(|n| fresh_folder(&root, n).unwrap().strip_prefix(&root).unwrap().to_string_lossy().into_owned()).collect();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(made, ["a_b", "a_b 2", "render", "a_b 3"]);
}

/// A development aid: write a PNG data URL into the app's cache and say where.
#[tauri::command]
async fn dev_image_save(app: AppHandle, png: String) -> Result<String, String> {
    let dir = cache_root(&app)?.join("dev");
    blocking(move || {
        std::fs::create_dir_all(&dir).map_err(unwritten(&dir))?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let out = dir.join(format!("design-{stamp}.png"));
        std::fs::write(&out, png_of(&png)?).map_err(unwritten(&out))?;
        Ok(out.to_string_lossy().into_owned())
    })
    .await
}

/// A template's scene, as a design with no folder of its own yet: its files stay in the template's.
#[tauri::command]
async fn design_template_open(app: AppHandle, name: String) -> Result<OpenedDesign, String> {
    let root = templates_root(&app)?;
    blocking(move || Ok(OpenedDesign { scene: disc_core::holo::project::open_template(&root, &name)?, dir: None, thumbs_current: false })).await
}

/// Writes the image to the disc the user agreed to, and to no other.
#[tauri::command]
async fn burn_iso_to_drive(app: AppHandle, state: State<'_, Studio>, drive_key: String, disc_id: Option<String>, iso_path: String, speed: u8, verify: bool) -> Result<(), String> {
    let cancel = fresh_cancel(&state);
    blocking(move || {
        let s = Session::begin(&drive_key, &cancel, &mut waiting(&app))?;
        s.burn(disc_id.as_deref(), &iso_path, speed, verify, cancel, move |p| {
            let _ = app.emit("burn://progress", p);
        })
    })
    .await
}

/// Erases the written rewritable disc the user agreed to, and gives the drives as they are after.
#[tauri::command]
async fn erase_disc(app: AppHandle, state: State<'_, Studio>, drive_key: String, disc_id: Option<String>) -> Result<Drives, String> {
    let cancel = fresh_cancel(&state);
    blocking(move || {
        Session::begin(&drive_key, &cancel, &mut waiting(&app))?.erase(disc_id.as_deref(), &cancel, &mut waiting(&app))?;
        Ok(session::known())
    })
    .await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Studio::default())
        .manage(depth_model::Seen::default())
        .manage(mcp::Mcp::default())
        .setup(|app| {
            mcp::start_if_enabled(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            set_words,
            list_optical_drives,
            settle_drive,
            get_presets,
            save_preset,
            delete_preset,
            export_preset,
            export_dis_preset,
            read_preset_file,
            holo_data_area,
            complete_preset,
            add_calibration_record,
            cancel_job,
            generate_calibration_iso,
            start_calibration,
            inspect_disc,
            inspect_burned_disc,
            eject_disc,
            erase_disc,
            user_locales,
            check_calibration_disc,
            analyze_artwork,
            burn_iso_to_drive,
            holo_load_mesh,
            scene_check,
            holo_scene_weights,
            holo_prepare,
            holo_response_tables,
            holo_build_scene_iso,
            design_folder_state,
            design_save,
            design_open,
            design_recents,
            design_forget_recent,
            design_relocate_recent,
            design_rename,
            design_templates,
            design_template_save,
            design_template_delete,
            design_template_open,
            design_thumb_save,
            dev_image_save,
            thanks_kit,
            text_picture_save,
            frame_save,
            read_video,
            model_frames,
            picture_url,
            render_save,
            render_folder,
            depth_model::depth_model,
            depth_model::depth_model_install,
            depth_model::depth_model_remove,
            depth_model::relief_frames,
            depth_model::relief_depth,
            mcp::mcp_state,
            mcp::mcp_enable,
            mcp::mcp_port,
            mcp::mcp_allow,
            mcp::mcp_reply,
            community::community_index,
            community::community_thumb,
            community::community_template_download,
            community::community_export,
            set_unsaved,
            quit_app,
            cache_iso_path,
            temp_dir_info,
            set_temp_dir,
            remove_cached_iso,
            system_info,
            recent_trace,
        ])
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                if hold_for_unsaved(w.app_handle()) || release_then_exit(w.app_handle()) {
                    api.prevent_close();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, e| {
            if let tauri::RunEvent::ExitRequested { api, .. } = e {
                if hold_for_unsaved(app) || release_then_exit(app) {
                    api.prevent_exit();
                }
            }
        });
}