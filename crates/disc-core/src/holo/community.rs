//! Templates shared through the community library (the `Discratcher-templates` repository).
//!
//! Going out, a design becomes a submission package: a zip of the design folder, a thumbnail and
//! a manifest naming every file with its size and SHA-256. Coming back, the library's index lists
//! each accepted template the same way, so every file downloaded is checked before it is kept.
//! Fetching is the caller's: this module never touches the network.

use super::model3d::{Item, Made, Scene};
use super::project::{self, ASSETS_DIR, DESIGN_FILE};
use crate::say;
use crate::words::{because, internal, unread, unwritten};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

pub const MANIFEST_FILE: &str = "manifest.json";
pub const THUMB_FILE: &str = "thumb.png";
/// Kept in a template downloaded from the library: the index entry it came from.
pub const SOURCE_FILE: &str = "source.json";
/// What an issue attachment and the library's mirror both take, with room to spare.
pub const MAX_PACKAGE_BYTES: u64 = 20 << 20;
pub const FORMAT: u32 = 1;

/// One file of a template, as the manifest and the index both list it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: u32,
    pub app: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub lamp_mm: [f64; 3],
    pub distance_mm: f64,
    pub files: Vec<FileEntry>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Author {
    pub login: String,
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub name: Option<String>,
}

/// An accepted template, as the library's index lists it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: String,
    pub version: u32,
    /// The library commit holding this version: its files are read at this commit, so they never change.
    pub rev: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub author: Author,
    pub lamp_mm: [f64; 3],
    pub distance_mm: f64,
    pub thumb: String,
    pub size: u64,
    pub files: Vec<FileEntry>,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub issue: u64,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Index {
    pub format: u32,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub blocked: Vec<String>,
    #[serde(default)]
    pub templates: Vec<Template>,
}

impl Index {
    /// The index as published, without anything withdrawn or unreadable by this app.
    pub fn parse(bytes: &[u8]) -> Result<Index, String> {
        let mut index: Index = serde_json::from_slice(bytes).map_err(|e| because(say!("wizard.communityFailed"), e))?;
        if index.format != FORMAT {
            return Err(because(say!("design.newer"), format_args!("index format {}", index.format)));
        }
        let blocked = index.blocked.clone();
        index.templates.retain(|t| !blocked.contains(&t.id) && t.files.iter().all(|f| safe_path(&f.path)));
        Ok(index)
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// A template file stays inside its folder: `design.json`, or something under `assets/`.
fn safe_path(path: &str) -> bool {
    let p = Path::new(path);
    let plain = !path.contains('\\') && p.components().all(|c| matches!(c, Component::Normal(_)));
    plain && (path == DESIGN_FILE || p.starts_with(ASSETS_DIR) && p.components().count() >= 2)
}

/// Write `scene` as a submission package at `out`: the design folder as saving makes it, the
/// thumbnail, and a manifest. Returns the package's size.
pub fn export(scene: &Scene, name: &str, description: &str, thumb_png: &[u8], app: &str, out: &Path) -> Result<u64, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(say!("holo.submitName"));
    }
    let lamp_mm = scene.lamp_mm.ok_or_else(|| internal("the design has no lamp"))?;
    let distance_mm = scene.distance_mm.unwrap_or(350.0);
    if !thumb_png.starts_with(b"\x89PNG") {
        return Err(internal("the thumbnail is not a PNG"));
    }
    let staging = std::env::temp_dir().join(format!("discratcher-submit-{}-{}", std::process::id(), sha256_hex(out.to_string_lossy().as_bytes()).get(..8).unwrap_or("x")));
    let _ = std::fs::remove_dir_all(&staging);
    let result = (|| {
        let mut scene = scene.clone();
        // Data files are the sharer's own and named by paths on their machine.
        scene.data = None;
        for item in scene.positions.iter_mut().flat_map(|p| &mut p.items) {
            if let Item::Picture(p) = item {
                p.made.take_if(|m| matches!(m, Made::Video { .. }));
            }
        }
        scene.description = Some(description.trim().to_string()).filter(|d| !d.is_empty());
        project::save(&staging, &scene)?;
        let mut files: Vec<(String, Vec<u8>)> = vec![(DESIGN_FILE.into(), std::fs::read(staging.join(DESIGN_FILE)).map_err(unread(&staging))?)];
        let mut assets: Vec<_> = std::fs::read_dir(staging.join(ASSETS_DIR)).map_err(unread(&staging))?.flatten().filter(|e| e.path().is_file()).collect();
        assets.sort_by_key(|e| e.file_name());
        for e in assets {
            let rel = format!("{ASSETS_DIR}/{}", e.file_name().to_string_lossy());
            files.push((rel, std::fs::read(e.path()).map_err(unread(e.path()))?));
        }
        files.push((THUMB_FILE.into(), thumb_png.to_vec()));
        let total: u64 = files.iter().map(|(_, b)| b.len() as u64).sum();
        if total > MAX_PACKAGE_BYTES {
            return Err(say!("holo.submitTooBig", size = format_args!("{:.1}", total as f64 / 1048576.0), max = MAX_PACKAGE_BYTES >> 20));
        }
        let manifest = Manifest {
            format: FORMAT,
            app: app.into(),
            name: name.into(),
            description: description.trim().into(),
            lamp_mm,
            distance_mm,
            files: files.iter().map(|(path, b)| FileEntry { path: path.clone(), size: b.len() as u64, sha256: sha256_hex(b) }).collect(),
        };
        let tmp = out.with_extension("zip.tmp");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&tmp).map_err(unwritten(out))?);
        // Pictures and models are compressed already; stored entries open anywhere.
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(internal)?;
        for (path, bytes) in std::iter::once((MANIFEST_FILE.to_string(), manifest_bytes)).chain(files) {
            zip.start_file(path, opts).map_err(internal)?;
            zip.write_all(&bytes).map_err(unwritten(out))?;
        }
        zip.finish().map_err(internal)?;
        std::fs::rename(&tmp, out).map_err(unwritten(out))?;
        Ok(std::fs::metadata(out).map(|m| m.len()).unwrap_or(total))
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

/// The folder a template from the library is kept in, beside the ones the user saved.
pub fn installed_dir(root: &Path, t: &Template) -> PathBuf {
    let id: String = t.id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    root.join(format!("{id}-{}", t.version))
}

/// The library entry a kept template came from; none for one the user saved.
pub fn source_of(dir: &Path) -> Option<Template> {
    serde_json::from_slice(&std::fs::read(dir.join(SOURCE_FILE)).ok()?).ok()
}

/// Make `t` a template folder under `root`, fetching each file with `fetch` (given the file's path
/// in the template) and keeping it only if its size and SHA-256 match the index. The entry itself
/// is kept with it, saying where it came from; an older version of it gives way, and a version
/// already kept is not fetched again. Returns the folder.
pub fn install(root: &Path, t: &Template, fetch: &mut dyn FnMut(&str) -> Result<Vec<u8>, String>) -> Result<PathBuf, String> {
    let dir = installed_dir(root, t);
    if dir.join(DESIGN_FILE).is_file() {
        return match source_of(&dir) {
            Some(s) if s.id == t.id && s.version == t.version => Ok(dir),
            _ => Err(say!("holo.folderOccupied")),
        };
    }
    if !t.files.iter().any(|f| f.path == DESIGN_FILE) || !t.files.iter().all(|f| safe_path(&f.path)) {
        return Err(because(say!("wizard.badDownload"), format_args!("the file list of {}", t.id)));
    }
    let tmp = dir.with_extension("part");
    let _ = std::fs::remove_dir_all(&tmp);
    let result = (|| {
        for f in &t.files {
            let bytes = fetch(&f.path)?;
            if bytes.len() as u64 != f.size || sha256_hex(&bytes) != f.sha256.to_ascii_lowercase() {
                return Err(because(say!("wizard.badDownload"), &f.path));
            }
            let at = tmp.join(&f.path);
            if let Some(parent) = at.parent() {
                std::fs::create_dir_all(parent).map_err(unwritten(parent))?;
            }
            std::fs::write(&at, bytes).map_err(unwritten(&at))?;
        }
        std::fs::create_dir_all(tmp.join(ASSETS_DIR)).map_err(unwritten(&tmp))?;
        std::fs::write(tmp.join(SOURCE_FILE), serde_json::to_vec_pretty(t).map_err(internal)?).map_err(unwritten(&tmp))?;
        std::fs::rename(&tmp, &dir).map_err(unwritten(&dir))?;
        Ok(dir.clone())
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
        return result;
    }
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let other = e.path();
        if other != dir && source_of(&other).is_some_and(|s| s.id == t.id) {
            let _ = std::fs::remove_dir_all(&other);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::holo::model3d::Position;
    use std::io::Read;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfake";

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("community-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn scene() -> Scene {
        let pos = Position { id: "a".into(), name: String::new(), phi_deg: 0.0, crops: vec![], neutral: None, spin: false, tilt_deg: 0.0, lamp_mm: None, distance_mm: None, items: vec![] };
        Scene { lamp_mm: Some([0.0, 100.0, 300.0]), distance_mm: Some(350.0), ..Scene::of(vec![pos]) }
    }

    #[test]
    fn a_package_lists_every_file_it_holds() {
        let d = temp("export");
        let out = d.join("t.zip");
        export(&scene(), "星", "一颗星", PNG, "0.2.1", &out).unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut text = String::new();
        zip.by_name(MANIFEST_FILE).unwrap().read_to_string(&mut text).unwrap();
        let m: Manifest = serde_json::from_str(&text).unwrap();
        assert_eq!((m.name.as_str(), m.lamp_mm, m.distance_mm), ("星", [0.0, 100.0, 300.0], 350.0));
        let names: Vec<_> = m.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(names, [DESIGN_FILE, THUMB_FILE]);
        for f in &m.files {
            let mut bytes = Vec::new();
            zip.by_name(&f.path).unwrap().read_to_end(&mut bytes).unwrap();
            assert_eq!(sha256_hex(&bytes), f.sha256);
        }
        assert!(export(&scene(), "  ", "", PNG, "0.2.1", &out).is_err());
        assert!(export(&scene(), "星", "", b"GIF89a", "0.2.1", &out).is_err());
    }

    #[test]
    fn a_package_does_not_say_where_a_video_was() {
        let d = temp("export-video");
        std::fs::write(d.join("f.png"), PNG).unwrap();
        let mut s = scene();
        s.positions[0].items = vec![serde_json::from_value(serde_json::json!({
            "kind": "picture", "id": "v", "path": d.join("f.png"), "x": 0, "y": 0, "size": 0.3, "rotationDeg": 0,
            "made": { "kind": "video", "path": "/Users/me/private.mp4", "startS": 0, "endS": 1 }
        })).unwrap()];
        let out = d.join("t.zip");
        export(&s, "星", "", PNG, "0.2.1", &out).unwrap();
        let mut text = String::new();
        zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap().by_name(DESIGN_FILE).unwrap().read_to_string(&mut text).unwrap();
        assert!(text.contains("f.png") && !text.contains("private"), "{text}");
    }

    fn template(files: Vec<FileEntry>) -> Template {
        Template {
            id: "12".into(),
            version: 2,
            rev: "abc".into(),
            name: "星".into(),
            description: String::new(),
            author: Author { login: "x".into(), id: 1, name: None },
            lamp_mm: [0.0, 100.0, 300.0],
            distance_mm: 350.0,
            thumb: "thumbs/12-2.png".into(),
            size: 0,
            files,
            license: "CC-BY-4.0".into(),
            issue: 12,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn entry(path: &str, bytes: &[u8]) -> FileEntry {
        FileEntry { path: path.into(), size: bytes.len() as u64, sha256: sha256_hex(bytes) }
    }

    #[test]
    fn install_keeps_only_files_matching_the_index() {
        let root = temp("install");
        let design = br#"{"version":2}"#;
        let t = template(vec![entry(DESIGN_FILE, design), entry("assets/a.png", PNG)]);
        let mut served = |p: &str| Ok(if p == DESIGN_FILE { design.to_vec() } else { PNG.to_vec() });
        let dir = install(&root, &t, &mut served).unwrap();
        assert_eq!(std::fs::read(dir.join("assets/a.png")).unwrap(), PNG);
        assert_eq!(source_of(&dir), Some(t.clone()));
        // Kept, so not fetched again.
        assert!(install(&root, &t, &mut |_| Err("offline".into())).is_ok());
        // A newer version takes the older one's place.
        let mut newer = t.clone();
        newer.version = 4;
        let newer_dir = install(&root, &newer, &mut served).unwrap();
        assert!(newer_dir.is_dir() && !dir.exists());
        // A folder the user saved under the same name is never taken for it.
        std::fs::create_dir_all(installed_dir(&root, &t)).unwrap();
        std::fs::write(installed_dir(&root, &t).join(DESIGN_FILE), design).unwrap();
        assert!(install(&root, &t, &mut served).is_err());

        let mut tampered = t.clone();
        tampered.version = 3;
        let mut wrong = |_: &str| Ok(b"other".to_vec());
        assert!(install(&root, &tampered, &mut wrong).is_err());
        assert!(!installed_dir(&root, &tampered).exists());
    }

    #[test]
    fn paths_stay_inside_the_template() {
        for bad in ["../x", "/etc/passwd", "assets/../../x", "assets", "other.json", "assets\\..\\x"] {
            assert!(!safe_path(bad), "{bad}");
        }
        assert!(safe_path("design.json") && safe_path("assets/a.png"));
        let json = br#"{"format":1,"blocked":["7"],"templates":[]}"#;
        assert_eq!(Index::parse(json).unwrap().blocked, ["7"]);
        assert!(Index::parse(br#"{"format":2}"#).is_err());
    }
}
