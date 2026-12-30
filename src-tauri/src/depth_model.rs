//! The depth model, installed only by those who want it: downloaded once, or taken from a file,
//! and kept with the app's data. Pictures are read by it on this machine and go nowhere.

use disc_core::depth::{self, DepthMap, Relief};
use disc_core::say;
use disc_core::words::{because, cancelled, detail, internal, unread, unwritten};
use image::RgbaImage;
use sha2::{Digest, Sha256};
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

const HOSTS: [&str; 2] = ["https://huggingface.co", "https://hf-mirror.com"];
/// The long edge a picture is made into frames at: past the disc's cells, more shows nothing.
const FRAME_EDGE: u32 = 1024;
/// A download that brings nothing for this long has stalled, and the other host is tried.
const STALL: Duration = Duration::from_secs(20);

fn model_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::data_file(app, "models")?.join(depth::MODEL_FILE))
}

/// The size of the installed model in bytes, or nothing without one.
#[tauri::command]
pub fn depth_model(app: AppHandle) -> Result<Option<u64>, String> {
    Ok(std::fs::metadata(model_path(&app)?).ok().map(|m| m.len()))
}

#[tauri::command]
pub fn depth_model_remove(app: AppHandle) -> Result<(), String> {
    match std::fs::remove_file(model_path(&app)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// Install the model: from the file `from` when given, else downloaded. It takes its place only
/// once whole and known to work.
#[tauri::command]
pub async fn depth_model_install(app: AppHandle, state: State<'_, crate::Studio>, from: Option<String>) -> Result<(), String> {
    let cancel = crate::fresh_cancel(&state);
    let to = model_path(&app)?;
    let folder = to.parent().expect("inside the models folder");
    std::fs::create_dir_all(folder).map_err(unwritten(folder))?;
    let part = to.with_extension("part");
    let got = match from {
        Some(from) => {
            let part = part.clone();
            crate::blocking(move || copy_model(Path::new(&from), &part)).await
        }
        None => download(&app, &cancel, &part).await,
    };
    let placed = got.and_then(|()| std::fs::rename(&part, &to).map_err(unwritten(&to)));
    if placed.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    placed
}

/// A file the user has: the published one, or another model of the kind, which has to run.
fn copy_model(from: &Path, part: &Path) -> Result<(), String> {
    std::fs::copy(from, part).map_err(|e| if e.kind() == std::io::ErrorKind::StorageFull { unwritten(part)(e) } else { unread(from)(e) })?;
    if sha256(part)? == depth::MODEL_SHA256 {
        return Ok(());
    }
    depth::estimate(part, &RgbaImage::from_fn(64, 64, |x, y| image::Rgba([x as u8 * 4, y as u8 * 4, 90, 255])))
        .map(|_| ())
        .map_err(|e| because(say!("depth.badFile"), detail(&e)))
}

fn sha256(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(unread(path))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        match file.read(&mut buf).map_err(unread(path))? {
            0 => return Ok(hex(&hash.finalize())),
            n => hash.update(&buf[..n]),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

async fn download(app: &AppHandle, cancel: &AtomicBool, part: &Path) -> Result<(), String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .user_agent(concat!("Discratcher/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(8))
        .read_timeout(STALL)
        .build()
        .map_err(internal)?;
    let mut last = String::new();
    for host in HOSTS {
        match fetch(app, &client, &format!("{host}/{}", depth::MODEL_PATH), cancel, part).await {
            Err(e) if !cancel.load(Ordering::Relaxed) => last = e,
            done => return done,
        }
    }
    // What is not the network's doing says so itself.
    Err(if last.contains('\n') { last } else { because(say!("depth.offline"), last) })
}

async fn fetch(app: &AppHandle, client: &reqwest::Client, url: &str, cancel: &AtomicBool, part: &Path) -> Result<(), String> {
    let mut answer = client.get(url).send().await.map_err(|e| e.to_string())?;
    if !answer.status().is_success() {
        return Err(format!("HTTP {}", answer.status().as_u16()));
    }
    let mut file = std::fs::File::create(part).map_err(unwritten(part))?;
    let (mut hash, mut got, mut told) = (Sha256::new(), 0u64, -1i64);
    while let Some(bytes) = answer.chunk().await.map_err(|e| e.to_string())? {
        if cancel.load(Ordering::Relaxed) {
            return cancelled();
        }
        got += bytes.len() as u64;
        if got > depth::MODEL_BYTES {
            return Err(because(say!("depth.badFile"), format_args!("{url}: {got} bytes")));
        }
        hash.update(&bytes);
        file.write_all(&bytes).map_err(unwritten(part))?;
        let percent = (got * 100 / depth::MODEL_BYTES) as i64;
        if percent != told {
            told = percent;
            let _ = app.emit("job://progress", percent);
        }
    }
    file.sync_all().map_err(unwritten(part))?;
    if hex(&hash.finalize()) != depth::MODEL_SHA256 {
        return Err(because(say!("depth.badFile"), format_args!("{url}: {got} bytes")));
    }
    Ok(())
}

/// The pictures last asked about and how near their parts are, the latest first, so that a change
/// of angle or depth draws the frames again without asking the model.
#[derive(Default)]
pub struct Seen(Mutex<Vec<(u64, Pictured)>>);
type Pictured = Arc<(RgbaImage, DepthMap)>;
/// As many reliefs as are worked on by turns.
const SEEN: usize = 4;

/// The picture at `path` with its depth, and what tells it from others.
fn pictured(seen: &Seen, model: &Path, path: &Path) -> Result<(u64, Pictured), String> {
    let picture = depth::open(path, FRAME_EDGE)?;
    let mut h = std::hash::DefaultHasher::new();
    (picture.dimensions(), picture.as_raw()).hash(&mut h);
    let key = h.finish();
    let known = seen.0.lock().unwrap().iter().find(|(k, _)| *k == key).map(|(_, both)| both.clone());
    let both = match known {
        Some(both) => both,
        None if !model.is_file() => return Err(say!("depth.missing")),
        None => {
            let depth = depth::estimate(model, &picture)?;
            Arc::new((picture, depth))
        }
    };
    let mut kept = seen.0.lock().unwrap();
    kept.retain(|(k, _)| *k != key);
    kept.insert(0, (key, both.clone()));
    kept.truncate(SEEN);
    Ok((key, both))
}

/// How near each part of the picture `image_path` is, for the editor to raise it by: the map's width
/// and height, then its points by rows from the top, 0 the farthest and 1 the nearest; all of them
/// 32 bits, little-endian.
#[tauri::command]
pub async fn relief_depth(app: AppHandle, image_path: String) -> Result<tauri::ipc::Response, String> {
    let model = model_path(&app)?;
    crate::blocking(move || {
        let (_, both) = pictured(&app.state::<Seen>(), &model, Path::new(&image_path))?;
        let map = &both.1;
        let mut out = Vec::with_capacity(8 + map.near.len() * 4);
        for side in [map.width, map.height] {
            out.extend((side as u32).to_le_bytes());
        }
        map.near.iter().for_each(|v| out.extend(v.to_le_bytes()));
        Ok(tauri::ipc::Response::new(out))
    })
    .await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReliefFrames {
    width: u32,
    height: u32,
    frames: Vec<String>,
}

/// The frames of `image_path` seen from one side to the other, kept with the app's working files.
#[tauri::command]
pub async fn relief_frames(app: AppHandle, image_path: String, relief: Relief) -> Result<ReliefFrames, String> {
    let relief = relief.checked()?;
    let model = model_path(&app)?;
    let dir = crate::kept_dir(&app, "frames")?;
    crate::blocking(move || {
        let (key, both) = pictured(&app.state::<Seen>(), &model, Path::new(&image_path))?;
        let (picture, map) = &*both;
        let put = |name: String, bytes: Vec<u8>| -> Result<String, String> {
            let at = dir.join(name);
            std::fs::write(&at, bytes).map_err(unwritten(&at))?;
            Ok(at.to_string_lossy().into_owned())
        };
        let mut h = std::hash::DefaultHasher::new();
        (key, relief.motion, relief.angle_deg.to_bits(), relief.thickness.to_bits(), relief.rotation_deg.to_bits(), relief.frames).hash(&mut h);
        let set = h.finish();
        let frames = (0..relief.frames)
            .map(|k| {
                let (bytes, ext) = depth::encode(depth::frame(picture, map, &relief, k))?;
                put(format!("relief-{set:016x}-{:02}.{ext}", k + 1), bytes)
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(ReliefFrames { width: picture.width(), height: picture.height(), frames })
    })
    .await
}
