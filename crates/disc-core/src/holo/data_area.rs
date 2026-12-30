//! The inner ring a design gives to files: they are written as a real file system there,
//! and the picture is solved and carved only outside it.

use crate::datafs::{self, DataLayout, DataSource};
use crate::ecma267::SECTOR_BYTES;
use super::model3d::Scene;
use crate::iso9660::{HOLO_VOLUME, SYSTEM_HEAD_SECTORS, SYSTEM_TAIL_SECTORS};
use crate::preset::DiscGeometryPreset;
use crate::spiral::Spiral;
use serde::{Deserialize, Serialize};

/// A DVD ECC block: the data area ends on one, as the image is written block by block.
const BLOCK: u32 = 16;
/// What room asked for by hand leaves of the disc to the picture, mm.
const MIN_PICTURE_MM: f64 = 2.0;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataArea {
    #[serde(default)]
    pub sources: Vec<DataSource>,
    /// Bytes of files the area is given room for by hand. Files that need more get more. How far
    /// out that reaches is the disc's to say, so it is worked out for each and never kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_bytes: Option<u64>,
}

impl DataArea {
    /// Nothing to write and no room asked for: the disc is all picture.
    pub fn is_empty(&self) -> bool {
        self.sources.is_empty() && self.room_bytes.is_none()
    }
}

/// What the designer shows about the area.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSummary {
    pub files: usize,
    pub bytes: u64,
    /// The most room this disc can give, leaving some of it to the picture.
    pub max_bytes: u64,
    /// Where the area ends on this disc, mm.
    pub outer_mm: f64,
}

pub struct Planned {
    pub layout: DataLayout,
    /// First sector after the area: the picture starts here.
    pub end_sector: u32,
    pub summary: DataSummary,
}

/// What `scene` writes for a computer to read: its files, under the name it gives the disc. A name
/// of its own needs a file system even with no files, as the plain one holds no Chinese.
pub fn plan_scene(scene: &Scene, preset: &DiscGeometryPreset, image_sectors: u32) -> Result<Option<Planned>, String> {
    let label = scene.volume_label.as_deref().map(str::trim).filter(|l| !l.is_empty());
    match &scene.data {
        Some(d) if !d.is_empty() => plan(d, preset, image_sectors, label.unwrap_or(HOLO_VOLUME)),
        _ => label.map(|l| lay_out(&DataArea::default(), preset, image_sectors, l)).transpose(),
    }
}

/// Lays the area out on this disc. None when the design has no area.
pub fn plan(area: &DataArea, preset: &DiscGeometryPreset, image_sectors: u32, label: &str) -> Result<Option<Planned>, String> {
    if area.is_empty() {
        return Ok(None);
    }
    lay_out(area, preset, image_sectors, label).map(Some)
}

fn lay_out(area: &DataArea, preset: &DiscGeometryPreset, image_sectors: u32, label: &str) -> Result<Planned, String> {
    let spiral = Spiral::new(preset.spiral_params())?;
    let total = image_sectors;
    let model = spiral.params.total_sectors;
    let entries = datafs::collect(&area.sources)?;
    let files = entries.len();
    let layout = datafs::plan(entries, label, total)?;
    let needed_end = layout.end_sector();
    let bytes = layout.content_bytes();
    let last = sector_at(&spiral, preset.outer_radius_mm - MIN_PICTURE_MM, total.min(model)).min(total.saturating_sub(SYSTEM_TAIL_SECTORS as u32)) / BLOCK * BLOCK;
    let spare = (last.saturating_sub(needed_end)) as u64 * SECTOR_BYTES as u64;
    let asked = area.room_bytes.unwrap_or(0).saturating_sub(bytes).min(spare);
    let end_sector = needed_end + (asked.div_ceil(SECTOR_BYTES as u64) as u32).div_ceil(BLOCK) * BLOCK;
    let outer_mm = spiral.radius_of_lba(end_sector.min(model));
    let summary = DataSummary { files, bytes, max_bytes: bytes + spare, outer_mm };
    Ok(Planned { layout, end_sector, summary })
}

/// The same disc as the picture sees it: nothing to draw inside `outer_mm`. An area that ends
/// within the sectors every image keeps plain takes nothing from it.
pub fn picture_preset(preset: &DiscGeometryPreset, planned: Option<&Planned>) -> DiscGeometryPreset {
    let mut p = preset.clone();
    if let Some(d) = planned.filter(|d| d.end_sector as usize > SYSTEM_HEAD_SECTORS) {
        p.inner_radius_mm = p.inner_radius_mm.max(d.summary.outer_mm);
    }
    p
}

/// The first sector at or beyond radius `r`.
fn sector_at(spiral: &Spiral, r: f64, total: u32) -> u32 {
    let (mut lo, mut hi) = (0u32, total);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if spiral.radius_of_lba(mid) < r {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::reference_preset;

    fn temp_file(name: &str, bytes: usize) -> String {
        let dir = std::env::temp_dir().join(format!("discratcher-area-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, vec![7u8; bytes]).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn no_area_leaves_the_disc_to_the_picture() {
        let p = reference_preset();
        assert!(plan(&DataArea::default(), &p, p.total_sectors, "T").unwrap().is_none());
        assert_eq!(picture_preset(&p, None), p);
    }

    #[test]
    fn the_ring_grows_with_the_files_and_can_be_given_more_room_by_hand() {
        let p = reference_preset();
        let path = temp_file("a.bin", 50 << 20);
        let auto = DataArea { sources: vec![DataSource { path: path.clone() }], room_bytes: None };
        let given = |room: u64, p: &DiscGeometryPreset| plan(&DataArea { room_bytes: Some(room), ..auto.clone() }, p, p.total_sectors, "T").unwrap().unwrap();
        let a = plan(&auto, &p, p.total_sectors, "T").unwrap().unwrap();
        // About 0.6 mm for 50 MB on this disc.
        assert!((a.summary.outer_mm - 24.8).abs() < 0.2, "{}", a.summary.outer_mm);
        assert_eq!(a.summary.outer_mm, Spiral::new(p.spiral_params()).unwrap().radius_of_lba(a.end_sector));
        assert_eq!(a.end_sector % BLOCK, 0);
        assert!(picture_preset(&p, Some(&a)).inner_radius_mm > p.inner_radius_mm);

        let wide = given(500 << 20, &p);
        assert_eq!(wide.end_sector - a.end_sector, (450 << 20) / SECTOR_BYTES as u32);
        assert!((wide.summary.outer_mm - 29.8).abs() < 0.3, "{}", wide.summary.outer_mm);

        // The same room is the same bytes on a disc that starts elsewhere, and reaches elsewhere on it.
        let other = DiscGeometryPreset { inner_radius_mm: p.inner_radius_mm - 0.1, ..p.clone() };
        let there = given(500 << 20, &other);
        assert_eq!(there.end_sector, wide.end_sector);
        assert!(there.summary.outer_mm < wide.summary.outer_mm - 0.05);

        // Room for less than the files need gives them what they need.
        assert_eq!(given(1 << 20, &p).end_sector, a.end_sector);
        // Nor does more than the disc holds take the whole picture.
        let over = given(u64::MAX, &p);
        assert!((over.summary.outer_mm - (p.outer_radius_mm - MIN_PICTURE_MM)).abs() < 0.01, "{}", over.summary.outer_mm);
        assert_eq!(given(over.summary.max_bytes, &p).end_sector, over.end_sector);

        // Room asked for before any file is added.
        let empty = plan(&DataArea { sources: vec![], room_bytes: Some(300 << 20) }, &p, p.total_sectors, "T").unwrap().unwrap();
        assert_eq!(empty.summary.files, 0);
        assert!(empty.end_sector as u64 * SECTOR_BYTES as u64 >= 300 << 20);
        std::fs::remove_file(path).ok();
    }
}
