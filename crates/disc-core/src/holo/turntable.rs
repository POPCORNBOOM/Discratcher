//! A disc looked at from several positions: turned to each, it shows that position's objects.
//!
//! A position is an ordinary scene in front of one fixed lamp and eye, with the disc turned by
//! its own angle. Tracks run in circles, so depth works best near 12 and 6 o'clock of that
//! position, and those places lie elsewhere on the disc for every other one. Each position is
//! solved by itself; a cell of the disc belongs to one position only. Everything no object
//! covers is one dark sequence (`design::BACKGROUND_MOTIF`), or on a CD whichever is darkest there.

use super::codebook::Codebook;
use super::design::{self, Responses, Solved};
use super::flat;
#[cfg(test)]
use super::design::ViewSpec;
use super::ink;
use super::lightfield;
use super::model3d::{self, Mesh, Position, Scene, SceneObject, Vertex};
use super::scene;
use super::testchart::{linear_srgb_to_oklab, OKLAB_M1, OKLAB_M2};
use crate::preset::DiscGeometryPreset;
use crate::say;
use crate::words::internal;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The tilts a moving view group is solved at, evenly across its sweep: its views.
pub const VIEWS: usize = 40;
/// The widest tilt either way allowed, degrees.
pub const MAX_TILT_DEG: f64 = 30.0;
/// Tilt either way used when the position does not choose one, degrees.
pub const DEFAULT_TILT_DEG: f64 = 3.5;
/// How bright a moving thing's white is asked to be: what every view can reach.
const MOVING_EXPOSURE: f64 = 0.6;
/// Half of standard adult interpupillary distance (64 mm, Dodgson 2004), mm.
pub(crate) const EYE_HALF_MM: f64 = 32.0;
/// Symmetric tilt spread (degrees) for the robust colour-cell pose set.
/// Chosen by bench sweep over {0.5, 1.0, 1.5, 2.0} deg and off-design weights {0.05..0.50}:
/// t=1.0 deg with eye_w=0.05, tilt_w=0.25 cuts 12h sweep mean dE from 0.2493 to 0.1752 (-30%)
/// and 1h30 sweep mean dE from 0.2634 to 0.2097 (-20%), while keeping 12h design mean dE at
/// 0.1094 and 12h white rel Y at 0.888 (vs 0.1290 / 0.826 at t=1.5, ew=0.10, tw=0.25).
pub(crate) const COLOUR_TILT_DEG: f64 = 1.0;
/// Weight of each binocular eye pose (+-EYE_HALF_MM) relative to the design pose (1.0).
/// Kept smaller than `COLOUR_TILT_WEIGHT` because +-32 mm at 350 mm is a +-5.2 deg shift;
/// chosen by bench sweep (see `COLOUR_TILT_DEG`).
pub(crate) const COLOUR_EYE_WEIGHT: f64 = 0.05;
/// Weight of each symmetric tilt pose (+-COLOUR_TILT_DEG) relative to the design pose (1.0).
/// Chosen by bench sweep (see `COLOUR_TILT_DEG`).
pub(crate) const COLOUR_TILT_WEIGHT: f64 = 0.25;
/// Oklab chroma (a, b) weight relative to lightness L.
/// Bench sweep over {0.50, 0.75, 1.00, 1.25, 1.50, 2.00, 3.00} showed 1.00 (exact isotropic
/// Euclidean Oklab distance, Ottosson 2020) achieves the lowest 12h sweep mean dE (0.1729)
/// and sweep p90 (0.2777); higher chroma weights monotonically hurt both sweep dE and white Y.
pub(crate) const COLOUR_OKLAB_CHROMA_WEIGHT: f64 = 1.0;
/// Gauss-Newton iterations in Oklab after the linear-RGB warm start.
/// Bench sweep over {0, 1, 2, 3, 4, 6} showed gn=0 (linear RGB) -> gn=3 improves 12h sweep dE
/// from 0.1865 to 0.1729 and 1h30 white Y from 0.619 to 0.742, with gn=4..6 changing <= 0.0001.
pub(crate) const COLOUR_GN_ITERS: usize = 3;
/// Early-stop squared L2 weight-step tolerance for Oklab Gauss-Newton iterations.
/// `diff2 < 1e-4` (`||dw||_2 < 0.01`, a <1% frame-share shift) stops converged cells early
/// while leaving all `colour_bench` position averages unchanged to within 0.0001 Oklab dE.
const COLOUR_GN_TOL2: f64 = 1e-4;
/// FISTA squared-step tolerance for the linear-RGB warm start before Oklab Gauss-Newton
/// (`||dw||_2 < 1e-4`, refined immediately by GN).
const COLOUR_WARM_QP_TOL2: f64 = 1e-8;
/// FISTA squared-step tolerance for each Oklab Gauss-Newton QP subproblem (`||dw||_2 < 1e-5`,
/// well below single-frame quantization and leaving `colour_bench` unchanged at the 4th decimal).
const COLOUR_GN_QP_TOL2: f64 = 1e-10;
/// Default target brightness scale for colour pictures.
pub const DEFAULT_PICTURE_EXPOSURE: f64 = 1.0;
/// The lamp, in the viewer's frame: right, up, towards the viewer.
pub const LAMP_MM: [f64; 3] = [150.0, 0.0, 400.0];
/// A cell is an object's when some view asks for this much light of it.
const LIT: f32 = 0.004;
/// Depth kept either side of an object's own, mm.
const THICKNESS_MM: f64 = 3.0;

type V3 = [f64; 3];

/// How the disc is meant to be lit and looked at, in the viewer's frame (x right, y up, z
/// towards the viewer, origin at the disc centre).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    pub distance_mm: f64,
    pub grid: usize,
    /// Every `stride`th cell of `grid` each way, for a quick look first: a grid `stride` times as
    /// coarse, whose colour cells are those of the full grid, so finer looks reuse them.
    pub stride: usize,
    /// The darkest a picture is carved (`carver::Tone::from_duty`), for where one shows under what
    /// moves.
    pub max_dark_duty_cycle: f64,
    pub max_light_duty_cycle: f64,
}

impl Default for Options {
    fn default() -> Self {
        Options { distance_mm: design::DEFAULT_DISTANCE_MM, grid: 512, stride: 1, max_dark_duty_cycle: 1.0, max_light_duty_cycle: 1.0 }
    }
}

impl Options {
    pub fn tone(&self) -> crate::carver::Tone {
        crate::carver::Tone::from_limits(self.max_dark_duty_cycle, self.max_light_duty_cycle)
    }
}

/// Turn a disc-frame point clockwise, as seen, by `t` radians. The disc picture has y down.
pub fn turn(p: V3, t: f64) -> V3 {
    let (s, c) = t.sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]
}

/// Eye and lamp, in the disc frame, for a disc turned so that `angle` is at the top.
pub fn eye_and_lamp(opts: &Options, lamp_mm: V3, head_x_mm: f64, angle: f64) -> (V3, V3) {
    let eye = [head_x_mm, 0.0, opts.distance_mm];
    (turn(eye, angle), turn(model3d::scene_to_disc(lamp_mm), angle))
}

/// As `eye_and_lamp`, the disc tilted left or right by `tilt` radians under a lamp and an eye
/// that stay where they are.
pub fn tilted_eye_and_lamp(opts: &Options, lamp_mm: V3, tilt: f64, angle: f64) -> (V3, V3) {
    let (s, c) = tilt.sin_cos();
    let roll = |p: V3| [p[0] * c - p[2] * s, p[1], p[0] * s + p[2] * c];
    (turn(roll([0.0, 0.0, opts.distance_mm]), angle), turn(roll(model3d::scene_to_disc(lamp_mm)), angle))
}

/// The disc's tilt, degrees, at `t` in `[0, 1]` of a sweep `tilt_deg` either way.
pub fn tilt_at(tilt_deg: f64, t: f64) -> f64 {
    tilt_deg * (2.0 * t - 1.0)
}

/// Eye and lamp in the disc frame at `t` in `[0, 1]` of the sweep.
pub fn pose_at(opts: &Options, lamp_mm: V3, tilt_deg: f64, t: f64, angle: f64) -> (V3, V3) {
    tilted_eye_and_lamp(opts, lamp_mm, tilt_at(tilt_deg, t).to_radians(), angle)
}

/// Where in the sweep view `v` is, 0 to 1.
fn time_of(v: usize) -> f64 {
    v as f64 / (VIEWS - 1) as f64
}

fn poses_across(opts: &Options, lamp_mm: V3, tilt_deg: f64, angle: f64) -> Vec<(V3, V3)> {
    (0..VIEWS).map(|v| pose_at(opts, lamp_mm, tilt_deg, time_of(v), angle)).collect()
}

/// How far a position's disc tilts either way for what moves on it, degrees: its own, or the default.
pub fn tilt_of(pos: &Position) -> f64 {
    if pos.tilt_deg > 0.0 {
        pos.tilt_deg.min(MAX_TILT_DEG)
    } else {
        DEFAULT_TILT_DEG
    }
}

/// Pick the codebook option (or plain data last) with the lowest peak rendered luminance over
/// `poses` across `crop`'s kept region on the written ring.
fn darkest_background(crop: &flat::PositionCrop<'_>, poses: &[(V3, V3)], resp: &Responses, preset: &DiscGeometryPreset) -> (usize, f64) {
    let k = resp.options;
    let plain = k - 1;
    let luma = |p: [f32; 3]| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
    let sample_grid = |grid: usize| -> Vec<V3> {
        let mut pts = Vec::new();
        for iy in 0..grid {
            let y = ((iy as f64 + 0.5) / grid as f64 - 0.5) * 2.0 * preset.outer_radius_mm;
            for ix in 0..grid {
                let x = ((ix as f64 + 0.5) / grid as f64 - 0.5) * 2.0 * preset.outer_radius_mm;
                if flat::on_ring(x, y, preset) && crop.kept(x, y) {
                    pts.push([x, y, 0.0]);
                }
            }
        }
        pts
    };
    let mut pts = sample_grid(28);
    if pts.is_empty() {
        pts = sample_grid(64);
    }
    if pts.is_empty() {
        return (0, 0.0);
    }

    let mut max_y = vec![0.0f64; k];
    for &(eye, lamp) in poses {
        let sc = scene::Scene { light_mm: lamp, camera_mm: eye, ..Default::default() };
        for &p in &pts {
            let (gt, gr) = scene::g_at(&sc, p[0], p[1]);
            let plain_y = luma(resp.at(plain, gt, gr));
            for j in 0..k {
                let y = (1.0 - resp.leak) * luma(resp.at(j, gt, gr)) + resp.leak * plain_y;
                if y > max_y[j] {
                    max_y[j] = y;
                }
            }
        }
    }

    let mut best = 0usize;
    let mut best_y = f64::INFINITY;
    for (j, &y) in max_y.iter().enumerate() {
        if y < best_y {
            best_y = y;
            best = j;
        }
    }
    (best, best_y)
}

/// The option whose brightest look over `poses`, for an eye used to the place, is the dimmest at
/// `(x, y)`.
fn darkest_at(x: f64, y: f64, poses: impl Iterator<Item = (V3, V3)>, resp: &Responses) -> usize {
    let mut brightest = vec![0.0f64; resp.options];
    for (eye, lamp) in poses {
        let (gt, gr) = scene::g_at(&scene::Scene { light_mm: lamp, camera_mm: eye, ..Default::default() }, x, y);
        for (j, b) in brightest.iter_mut().enumerate() {
            *b = b.max(lightfield::luma(resp.adapted(j, gt, gr)));
        }
    }
    (0..resp.options).min_by(|&a, &b| brightest[a].total_cmp(&brightest[b])).unwrap_or(0)
}

fn place_normalized_with(norm: &Mesh, obj: &SceneObject, transform: Option<&[f64; 16]>, angle: f64, thickness_mm: f64) -> Mesh {
    let mut m = model3d::place_normalized_with(norm, obj, transform);
    let at_z = obj.position_mm[2] + transform.map_or(0.0, |t| t[11]);
    settle(&mut m, at_z, thickness_mm);
    let materials = m.materials.clone();
    let tris = m.tris.into_iter().map(|tri| tri.map(|v| Vertex { pos: turn(v.pos, angle), normal: turn(v.normal, angle), ..v })).collect();
    Mesh { tris, materials }
}

/// An object's mesh in the disc frame, with an optional scene-space transform `T` applied about
/// the disc's surface below or above the object before thickness easing (`settle`).
pub fn place_with(mesh: &Mesh, obj: &SceneObject, transform: Option<&[f64; 16]>, angle: f64, thickness_mm: f64) -> Result<Mesh, String> {
    let norm = model3d::normalize_mesh(mesh)?;
    Ok(place_normalized_with(&norm, obj, transform, angle, thickness_mm))
}

/// An object's mesh in the disc frame, for a position that has `angle` at the top.
///
/// Its depth is eased into `thickness_mm` either side of where the viewer mostly sees it, and
/// that place is put at the depth the object was given: what is near the disc's own surface is
/// sharp, and what is far from it smears.
pub fn place(mesh: &Mesh, obj: &SceneObject, angle: f64, thickness_mm: f64) -> Result<Mesh, String> {
    place_with(mesh, obj, None, angle, thickness_mm)
}

fn settle(m: &mut Mesh, at_mm: f64, thickness_mm: f64) {
    if thickness_mm <= 0.0 {
        return;
    }
    // The depth half of the surface seen from in front lies before, on a coarse grid.
    let Some((lo, hi)) = m.bounds() else { return };
    const N: usize = 96;
    let size = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-6) / N as f64;
    let mut front = vec![f64::NEG_INFINITY; N * N];
    for tri in &m.tris {
        // A triangle is smaller than a cell in any model worth easing: its corners will do,
        // and its middle for those that are not.
        let mid = [0, 1, 2].map(|c| (tri[0].pos[c] + tri[1].pos[c] + tri[2].pos[c]) / 3.0);
        for p in tri.iter().map(|v| v.pos).chain([mid]) {
            let (x, y) = ((((p[0] - lo[0]) / size) as usize).min(N - 1), (((p[1] - lo[1]) / size) as usize).min(N - 1));
            front[y * N + x] = front[y * N + x].max(p[2]);
        }
    }
    let mut seen: Vec<f64> = front.into_iter().filter(|z| z.is_finite()).collect();
    seen.sort_by(|a, b| a.total_cmp(b));
    let focus = seen[seen.len() / 2];
    for v in m.tris.iter_mut().flatten() {
        let d = v.pos[2] - focus;
        v.pos[2] = at_mm + thickness_mm * (d / thickness_mm).tanh();
    }
}

/// The scene's positions with what each shows, or one, not turned, when it has none.
fn positions(scene: &Scene) -> Vec<Position> {
    if !scene.positions.is_empty() {
        let mut shown = scene.positions.clone();
        for p in &mut shown {
            p.items.retain(|i| match i {
                model3d::Item::Model(o) => o.visible,
                model3d::Item::Picture(p) => p.visible,
            });
        }
        return shown;
    }
    vec![unturned()]
}

/// A position with nothing in it, not turned.
fn unturned() -> Position {
    Position { id: String::new(), name: String::new(), phi_deg: 0.0, crops: vec![], neutral: None, spin: false, tilt_deg: 0.0, lamp_mm: None, distance_mm: None, items: vec![] }
}

#[derive(Clone)]
pub struct Solution {
    pub solved: Arc<Solved>,
    /// The disc the pictures take.
    pub flat: Arc<flat::FlatOwners>,
}

/// Where cell `c` of `opts.grid` stands on the disc, as a share of its diameter from the centre:
/// where its first cell of the full grid does.
fn cell_at(c: usize, opts: &Options) -> (f64, f64) {
    let (n, stride) = (opts.grid, opts.stride);
    let fine = (n * stride) as f64;
    (((c % n * stride) as f64 + 0.5) / fine - 0.5, ((c / n * stride) as f64 + 0.5) / fine - 0.5)
}

/// Everything a position shows that the tilt moves: its models that stand together in the list,
/// drawn as one, and its animations.
enum Moving<'a> {
    /// Top first, each with its mesh.
    Models(Vec<(&'a SceneObject, Mesh)>),
    /// What each frame shows of the solve grid.
    Animation(Vec<Vec<[f32; 2]>>),
}

impl Moving<'_> {
    /// The light of each cell in view `v`, and how much of it is covered.
    fn view(&self, v: usize, pos: &Position, opts: &Options, preset: &DiscGeometryPreset) -> Cow<'_, [[f32; 2]]> {
        match self {
            Moving::Models(models) => {
                let (t, angle) = (time_of(v), pos.phi_deg.to_radians());
                let placed: Vec<(Mesh, ink::Style)> = models
                    .iter()
                    .map(|(o, mesh)| (place_normalized_with(mesh, o, Some(&o.motion.sample(t)), angle, THICKNESS_MM), o.style))
                    .collect();
                // Higher in the list draws over lower in every view; depth decides only between equals.
                let ranks: Vec<u32> = (0..models.len()).map(|i| (models.len() - i) as u32).collect();
                Cow::Owned(ink::draw(&placed, &ranks, angle, opts.grid, preset.inner_radius_mm, preset.outer_radius_mm))
            }
            // More frames than views would leave some unseen; the editor refuses them.
            Moving::Animation(frames) => Cow::Borrowed(&frames[(v * frames.len() / VIEWS).min(frames.len() - 1)]),
        }
    }
}

/// A model as frames of an animation, all of one size and at one place: what each view of it shows.
pub struct ModelFrames {
    /// Their middle and long edge as a layer has them, in the position's own frame.
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub frames: Vec<image::GrayAlphaImage>,
}

/// `o` drawn alone in every view, as it is solved; none where it lies off the disc. A model that
/// stands still gives the same frame twice, so that what is made of it is an animation too.
pub fn model_frames(o: &SceneObject, preset: &DiscGeometryPreset) -> Result<Option<ModelFrames>, String> {
    // The solve's own grid: ink is drawn some cells wide, so a finer one would thin the lines.
    let opts = Options::default();
    let n = opts.grid;
    // Whole, for the copy may be moved off the hole.
    let preset = DiscGeometryPreset { inner_radius_mm: 0.0, ..preset.clone() };
    let model = Moving::Models(vec![(o, model3d::normalize_mesh(&*model3d::load_mesh_or_builtin(&o.path)?)?)]);
    let mut views: Vec<_> = (0..VIEWS).map(|v| model.view(v, &unturned(), &opts, &preset)).collect();
    if views.iter().all(|v| *v == views[0]) {
        views.truncate(2);
    }
    let covered = |c: usize| views.iter().any(|v| v[c][1] > 0.0);
    let (mut x0, mut x1, mut y0, mut y1) = (n, 0, n, 0);
    for c in (0..n * n).filter(|&c| covered(c)) {
        (x0, x1, y0, y1) = (x0.min(c % n), x1.max(c % n + 1), y0.min(c / n), y1.max(c / n + 1));
    }
    if x0 >= x1 {
        return Ok(None);
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let frames = views.iter().map(|v| {
        image::GrayAlphaImage::from_fn(w as u32, h as u32, |x, y| {
            let [light, cover] = v[(y0 + y as usize) * n + x0 + x as usize];
            // A frame covers a spot or it does not (`flat::frame_shown`), and its grey is the light it asks for.
            image::LumaA(if cover >= 0.5 { [(light / cover * 255.0).round().clamp(0.0, 255.0) as u8, 255] } else { [0, 0] })
        })
    });
    let middle = |a: usize, b: usize| (a + b) as f64 / 2.0 / n as f64 - 0.5;
    Ok(Some(ModelFrames { x: middle(x0, x1), y: middle(y0, y1), size: w.max(h) as f64 / n as f64, frames: frames.collect() }))
}

/// Whether the tilt moves anything on `pos`. One that spins has no tilt: its models are left out
/// and its animations stand still, since solving each cell at its own turn would tear them apart.
fn moves(pos: &Position) -> bool {
    !pos.spin
        && pos.items.iter().any(|i| match i {
            model3d::Item::Model(o) => o.visible,
            model3d::Item::Picture(p) => p.animated(),
        })
}

/// What shows in a cell of the grid within one position: nothing, one of its still pictures, by
/// its number among them, or the views as they were put together.
#[derive(Clone, Copy, PartialEq)]
enum Shows {
    Nothing,
    Picture(usize),
    Views,
}

/// One position put together, before its crop: what shows each cell, and the weights of the
/// cells its views are solved for.
struct Merged {
    shows: Vec<Shows>,
    views: Patch,
}

/// Solved cells, in order, and their weights.
#[derive(Default)]
struct Patch {
    cells: Vec<u32>,
    /// What each cell was asked to show, so that one asked the same again is not solved again.
    asked: Vec<u64>,
    weights: Vec<f32>,
}

/// Told how far a solve is, 0 to 1; from many threads at once, so not always in order.
pub type Told<'a> = &'a (dyn Fn(f64) + Sync);

/// The stretch of `told` from `from` to `to`, as a whole of its own.
fn stretch(told: Told<'_>, from: f64, to: f64) -> impl Fn(f64) + Sync + '_ {
    move |f| told(from + (to - from) * f)
}

/// Called as each of `of` is done, tells of every hundredth of them.
fn counting(told: Told<'_>, of: usize) -> impl Fn() + Sync + '_ {
    let done = std::sync::atomic::AtomicUsize::new(0);
    move || {
        let i = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if i * 100 / of != (i - 1) * 100 / of {
            told(i as f64 / of as f64);
        }
    }
}

/// How much of the time putting a position together takes drawing its views; the rest solves its cells.
const DRAWN: f64 = 0.3;

/// Puts everything `pos` shows together, view by view, and solves each cell for all its views at
/// once. `pictures` are the position's still ones; `before` are cells solved under the same light.
///
/// A cell nothing moving ever covers is its topmost picture's, carved or in colour as it would be
/// alone. Under what moves, a grey picture is part of every view that leaves it uncovered, as
/// bright as it is carved beside it. A colour picture is not: its cells are its own or gone.
#[allow(clippy::too_many_arguments)]
fn merge(pos: &Position, pictures: &[&flat::Picture], lamp_mm: V3, opts: &Options, resp: &Responses, preset: &DiscGeometryPreset, before: Option<&Patch>, told: Told<'_>) -> Result<Merged, String> {
    let (n, angle) = (opts.grid, pos.phi_deg.to_radians());
    let across = 2.0 * preset.outer_radius_mm;
    let mut shows = vec![Shows::Nothing; n * n];
    // The grey left bare under what moves, as the share of light bytes carved there.
    let mut under = vec![f32::NAN; n * n];
    let mut views: Vec<Vec<[f32; 2]>> = if moves(pos) { vec![vec![[0.0; 2]; n * n]; VIEWS] } else { vec![] };
    let tone = opts.tone();

    // Top first; a picture closes the cells it covers to all that lies below.
    let mut closed = vec![false; n * n];
    // `ranks` are the items `moving` is of.
    let mut add = |moving: Moving, ranks: std::ops::Range<usize>, closed: &[bool], shows: &mut [Shows]| {
        let share = |rank: usize| DRAWN * rank as f64 / pos.items.len() as f64;
        let told = stretch(told, share(ranks.start), share(ranks.end));
        let drawn = counting(&told, VIEWS);
        views.par_iter_mut().enumerate().for_each(|(v, all)| {
            let own = moving.view(v, pos, opts, preset);
            for (c, (all, own)) in all.iter_mut().zip(own.iter()).enumerate() {
                if own[1] > 0.0 && !closed[c] {
                    let left = 1.0 - all[1];
                    *all = [all[0] + left * own[0], all[1] + left * own[1]];
                }
            }
            drawn();
        });
        shows.par_iter_mut().enumerate().filter(|(c, _)| !closed[*c]).for_each(|(c, s)| {
            if views.iter().any(|v| v[c][1] > 0.0) {
                *s = Shows::Views;
            }
        });
    };
    let mut models: Vec<(&SceneObject, Mesh)> = vec![];
    for (rank, item) in pos.items.iter().enumerate() {
        match item {
            model3d::Item::Model(o) if o.visible && !pos.spin => {
                models.push((o, model3d::normalize_mesh(&*model3d::load_mesh_or_builtin(&o.path)?)?));
            }
            model3d::Item::Model(_) => {}
            model3d::Item::Picture(image) => {
                if !models.is_empty() {
                    add(Moving::Models(std::mem::take(&mut models)), rank - 1..rank, &closed, &mut shows);
                }
                if let Some((i, pic)) = pictures.iter().enumerate().find(|(_, p)| p.rank == rank) {
                    shows.par_iter_mut().zip(&mut closed).zip(&mut under).enumerate().filter(|(_, ((_, closed), _))| !**closed).for_each(|(c, ((shows, closed), under))| {
                        let (x, y) = cell_at(c, opts);
                        if !flat::on_ring(x * across, y * across, preset) {
                            return;
                        }
                        let Some(grey) = pic.covered(x, y) else { return };
                        *closed = true;
                        if *shows == Shows::Nothing {
                            *shows = Shows::Picture(i);
                        } else if !pic.colour {
                            *under = tone.light(grey) / 255.0;
                        }
                    });
                } else {
                    let frames = image.all_frames().map(|layer| flat::frame_shown(layer, angle, n, preset)).collect::<Result<_, _>>()?;
                    add(Moving::Animation(frames), rank..rank + 1, &closed, &mut shows);
                }
            }
        }
    }
    if !models.is_empty() {
        add(Moving::Models(models), pos.items.len() - 1..pos.items.len(), &closed, &mut shows);
    }

    // Covered but dark in every view, a cell stays bare, and hides what lies below all the same.
    let bare = |c: usize| under[c].is_nan() || views.iter().all(|v| v[c][1] >= 1.0);
    shows.par_iter_mut().enumerate().for_each(|(c, s)| {
        if *s == Shows::Views && bare(c) && views.iter().all(|v| v[c][0] <= LIT) {
            *s = Shows::Nothing;
        }
    });
    let cells: Vec<u32> = (0..n * n).filter(|&c| shows[c] == Shows::Views).map(|c| c as u32).collect();
    let poses = if cells.is_empty() { vec![] } else { poses_across(opts, lamp_mm, tilt_of(pos), angle) };
    let carved = if cells.iter().any(|&c| !under[c as usize].is_nan()) { Some(design::carve_looks(preset.media, preset.bit_um())) } else { None };
    let asks = |c: u32| Asked {
        views: views.iter().map(|v| v[c as usize]).collect(),
        under: Some(under[c as usize]).filter(|g| !g.is_nan()),
    };
    let views = solve_cells(cells, asks, &poses, carved.as_deref().map(Vec::as_slice), pos.neutral.unwrap_or(0.0).max(0.0), opts, resp, preset, before, &stretch(told, DRAWN, 1.0));
    Ok(Merged { shows, views })
}

/// What a cell is to show in each view: its light and how much of it is covered, over a grey
/// picture carved with this share of light bytes, or over nothing.
struct Asked {
    views: Vec<[f32; 2]>,
    under: Option<f32>,
}

impl Asked {
    fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        self.views.iter().for_each(|v| v.map(f32::to_bits).hash(&mut h));
        self.under.map(f32::to_bits).hash(&mut h);
        h.finish()
    }
}

/// The weights of each of `cells`, for all of `poses` at once. `carved` is what the carve page's
/// bytes look like at even steps of their share of light bytes.
#[allow(clippy::too_many_arguments)]
fn solve_cells(
    cells: Vec<u32>,
    asks: impl Fn(u32) -> Asked + Sync,
    poses: &[(V3, V3)],
    carved: Option<&[Vec<[f32; 3]>]>,
    neutral: f64,
    opts: &Options,
    resp: &Responses,
    preset: &DiscGeometryPreset,
    before: Option<&Patch>,
    told: Told<'_>,
) -> Patch {
    let done = counting(told, cells.len());
    let n = opts.grid;
    let k = resp.options;
    let plain = k - 1;
    let luma = |p: [f32; 3]| 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
    let colour = neutral.sqrt();
    let solved: Vec<(u64, Vec<f32>)> = cells
        .par_iter()
        .map(|&c| {
            let asked = asks(c);
            let key = asked.key();
            if let Some((b, i)) = before.and_then(|b| Some((b, b.cells.binary_search(&c).ok()?))).filter(|(b, i)| b.asked[*i] == key) {
                done();
                return (key, b.weights[i * k..(i + 1) * k].to_vec());
            }
            let c = c as usize;
            let x = (((c % n) as f64 + 0.5) / n as f64 - 0.5) * 2.0 * preset.outer_radius_mm;
            let y = (((c / n) as f64 + 0.5) / n as f64 - 0.5) * 2.0 * preset.outer_radius_mm;
            let (mut g, mut h) = (vec![0.0f64; k * k], vec![0.0f64; k]);
            let mut row = vec![0.0f64; k];
            let mut add = |row: &[f64], b: f64| {
                for p in 0..k {
                    h[p] += row[p] * b;
                    let (a, g) = (row[p], &mut g[p * k + p..(p + 1) * k]);
                    for (g, r) in g.iter_mut().zip(&row[p..]) {
                        *g += a * r;
                    }
                }
            };
            for ((eye, lamp), [light, cover]) in poses.iter().zip(&asked.views) {
                let (gt, gr) = scene::g_at(&scene::Scene { light_mm: *lamp, camera_mm: *eye, ..Default::default() }, x, y);
                let cols: Vec<[f32; 3]> = (0..k).map(|j| resp.adapted(j, gt, gr)).collect();
                let mut t = *light as f64 * MOVING_EXPOSURE;
                if let (Some(grey), Some(carved)) = (asked.under, carved) {
                    let at = grey as f64 * (carved.len() - 1) as f64;
                    let i = (at as usize).min(carved.len() - 2);
                    let look = |i: usize| luma(resp.adapted_look(&carved[i], gt, gr));
                    t += (1.0 - *cover as f64) * (look(i) + (look(i + 1) - look(i)) * (at - i as f64));
                }
                for j in 0..k {
                    row[j] = (1.0 - resp.leak) * luma(cols[j]);
                }
                add(&row, (t - resp.leak * luma(cols[plain])).max(0.0));
                // Black has no colour to match. Elsewhere each channel is asked to equal the
                // brightness, so that a cell too dim to reach its target is still neutral.
                if colour > 0.0 && t > 1e-6 {
                    let grey = luma(cols[plain]);
                    for ch in 0..3 {
                        for j in 0..k {
                            row[j] = colour * (1.0 - resp.leak) * (cols[j][ch] as f64 - luma(cols[j]));
                        }
                        add(&row, -colour * resp.leak * (cols[plain][ch] as f64 - grey));
                    }
                }
            }
            for p in 0..k {
                for q in 0..p {
                    g[p * k + q] = g[q * k + p];
                }
            }
            let w = design::solve_simplex_qp(&g, &h, k).into_iter().map(|w| w as f32).collect();
            done();
            (key, w)
        })
        .collect();
    let (asked, weights): (Vec<u64>, Vec<Vec<f32>>) = solved.into_iter().unzip();
    Patch { cells, asked, weights: weights.concat() }
}

#[inline]
fn srgb_to_linear(v: f32) -> f64 {
    let c = (v as f64 / 255.0).clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Where a spinning position is looked at, radians clockwise from 12 o'clock: a quarter turn on
/// from the lamp, 3 o'clock under a lamp straight above. Each place is solved for there, and a
/// place shows right only while the light along the track stays as it was. The eye is on the
/// disc's axis, so only the lamp gives light along the track, and across from it that is at its
/// most: turning barely changes it, and colour stays right over the widest turn, about 30 degrees
/// against a few elsewhere. Where the lamp stands right above the centre, 3 o'clock.
/// `usability.ts` `spinLookDeg` is the same.
pub fn spin_look(lamp_mm: V3) -> f64 {
    let azimuth = if lamp_mm[0].hypot(lamp_mm[1]) < 1e-6 { 0.0 } else { lamp_mm[0].atan2(lamp_mm[1]) };
    (azimuth + std::f64::consts::FRAC_PI_2).rem_euclid(std::f64::consts::TAU)
}

/// How far the disc is turned when its solve-grid point (`x`, `y`) (mm, y down) is seen at
/// `look` radians, clockwise from 12 o'clock: `turn` moves a point clockwise as seen by its angle.
pub fn spin_angle(x: f64, y: f64, look: f64) -> f64 {
    x.atan2(-y) - look
}

/// Floor on LMS components when differentiating x^(1/3) in Oklab Gauss-Newton so dark cells
/// keep a finite, well-conditioned Jacobian (1e-4^(1/3) = 0.0464, derivative <= 155).
const OKLAB_LMS_JAC_FLOOR: f64 = 1e-4;

/// Analytical Jacobian d(L, a, b) / d(r, g, b) of `linear_srgb_to_oklab` at `rgb`.
fn oklab_jacobian(rgb: [f64; 3]) -> [[f64; 3]; 3] {
    let mut d = [0.0f64; 3];
    for i in 0..3 {
        let lms_i = OKLAB_M1[i][0] * rgb[0] + OKLAB_M1[i][1] * rgb[1] + OKLAB_M1[i][2] * rgb[2];
        let c = lms_i.max(OKLAB_LMS_JAC_FLOOR).cbrt();
        d[i] = 1.0 / (3.0 * c * c);
    }
    let mut jac = [[0.0f64; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            jac[r][c] = OKLAB_M2[r][0] * d[0] * OKLAB_M1[0][c]
                + OKLAB_M2[r][1] * d[1] * OKLAB_M1[1][c]
                + OKLAB_M2[r][2] * d[2] * OKLAB_M1[2][c];
        }
    }
    jac
}

/// Build the weighted pose set around the design pose for a colour picture turned by `angle` rad:
/// design pose (weight 1.0), left/right binocular eyes (`+-EYE_HALF_MM`), and symmetric tilts
/// (`+-COLOUR_TILT_DEG`), using the same helpers as the benchmark harness.
pub(crate) fn colour_poses(opts: &Options, lamp_mm: V3, angle: f64) -> [((V3, V3), f64); 5] {
    let t = COLOUR_TILT_DEG.to_radians();
    [
        (eye_and_lamp(opts, lamp_mm, 0.0, angle), 1.0),
        (eye_and_lamp(opts, lamp_mm, -EYE_HALF_MM, angle), COLOUR_EYE_WEIGHT),
        (eye_and_lamp(opts, lamp_mm, EYE_HALF_MM, angle), COLOUR_EYE_WEIGHT),
        (tilted_eye_and_lamp(opts, lamp_mm, -t, angle), COLOUR_TILT_WEIGHT),
        (tilted_eye_and_lamp(opts, lamp_mm, t, angle), COLOUR_TILT_WEIGHT),
    ]
}

/// Solve one disc cell's codebook weights for a colour picture over a weighted pose set in Oklab.
///
/// Minimises the pose-weighted sum of squared Oklab errors (Ottosson 2020) via Gauss-Newton
/// iterations on the simplex (`design::solve_simplex_qp`), warm-started from a pose-weighted
/// linear-RGB solve and safeguarded by monotone backtracking on the exact Oklab objective.
///
/// Black and near-black targets use the exact same multi-pose Oklab objective so entries whose
/// narrow spectral lines enter the visible band under small tilts are rejected.
///
/// Per-cell lightness compression and constant-L chroma pre-clipping were ablated on the bench
/// and omitted: direct Oklab least-squares (`COLOUR_OKLAB_CHROMA_WEIGHT = 1.0`) outperformed both
/// `Clamp` and `LinearCompress` on every bench metric and holds edge-of-reach hues from washing
/// out directly.
pub(crate) fn solve_colour_cell(
    x: f64,
    y: f64,
    rgb: [f32; 3],
    exposure: f64,
    poses: &[((V3, V3), f64)],
    resp: &Responses,
) -> Vec<f32> {
    let k = resp.options;
    let plain = k - 1;
    let n_poses = poses.len();
    let inv_exp = 1.0 / exposure.max(1e-9);

    // Normalise pose weights so they sum to 1.
    let w_sum: f64 = poses.iter().map(|p| p.1).sum::<f64>().max(1e-12);
    let alphas: Vec<f64> = poses.iter().map(|p| p.1 / w_sum).collect();

    // Precompute exposure-normalised linear RGB (what the drive adds included) per pose and entry.
    let mut cols: Vec<[f64; 3]> = Vec::with_capacity(n_poses * k);
    for &((eye, lamp), _) in poses {
        let (gt, gr) = scene::g_at(&scene::Scene { light_mm: lamp, camera_mm: eye, ..Default::default() }, x, y);
        let pl = resp.adapted(plain, gt, gr);
        for j in 0..k {
            let c = resp.adapted(j, gt, gr);
            cols.push([
                ((1.0 - resp.leak) * c[0] as f64 + resp.leak * pl[0] as f64) * inv_exp,
                ((1.0 - resp.leak) * c[1] as f64 + resp.leak * pl[1] as f64) * inv_exp,
                ((1.0 - resp.leak) * c[2] as f64 + resp.leak * pl[2] as f64) * inv_exp,
            ]);
        }
    }

    let target_lin = [srgb_to_linear(rgb[0]), srgb_to_linear(rgb[1]), srgb_to_linear(rgb[2])];
    let target_lab = linear_srgb_to_oklab(target_lin);

    // Reusable buffers for QP construction.
    let mut g = vec![0.0f64; k * k];
    let mut h = vec![0.0f64; k];
    let mut row = vec![0.0f64; k];

    // Accumulate one weighted residual row (row . w - b)^2 into (G, h).
    let add_row = |g: &mut [f64], h: &mut [f64], row: &[f64], b: f64| {
        for p in 0..k {
            h[p] += row[p] * b;
            let (a, g_row) = (row[p], &mut g[p * k + p..(p + 1) * k]);
            for (g_cell, &r) in g_row.iter_mut().zip(&row[p..]) {
                *g_cell += a * r;
            }
        }
    };

    // Warm start: linear-RGB least squares across the weighted pose set.
    for (m, &am) in alphas.iter().enumerate() {
        let sw = am.sqrt();
        let p_cols = &cols[m * k..(m + 1) * k];
        for ch in 0..3 {
            for j in 0..k {
                row[j] = sw * p_cols[j][ch];
            }
            add_row(&mut g, &mut h, &row, sw * target_lin[ch]);
        }
    }
    for p in 0..k {
        for q in 0..p {
            g[p * k + q] = g[q * k + p];
        }
    }
    let mut w = vec![0.0f64; k];
    design::solve_simplex_qp_warm_into(&g, &h, k, None, COLOUR_WARM_QP_TOL2, &mut w);

    let cw = COLOUR_OKLAB_CHROMA_WEIGHT;
    let cw2 = cw * cw;
    let eval_obj = |w: &[f64]| -> f64 {
        let mut total = 0.0;
        for (m, &am) in alphas.iter().enumerate() {
            let p_cols = &cols[m * k..(m + 1) * k];
            let mut c = [0.0f64; 3];
            for (j, &wj) in w.iter().enumerate() {
                if wj > 0.0 {
                    c[0] += wj * p_cols[j][0];
                    c[1] += wj * p_cols[j][1];
                    c[2] += wj * p_cols[j][2];
                }
            }
            let lab = linear_srgb_to_oklab(c);
            let dl = lab[0] - target_lab[0];
            let da = lab[1] - target_lab[1];
            let db = lab[2] - target_lab[2];
            total += am * (dl * dl + cw2 * (da * da + db * db));
        }
        total
    };

    let mut f_cur = eval_obj(&w);
    let mut w_cand = vec![0.0f64; k];
    let mut w_try = vec![0.0f64; k];

    // Gauss-Newton iterations in Oklab.
    for _ in 0..COLOUR_GN_ITERS {
        g.fill(0.0);
        h.fill(0.0);
        for (m, &am) in alphas.iter().enumerate() {
            let p_cols = &cols[m * k..(m + 1) * k];
            let mut c = [0.0f64; 3];
            for (j, &wj) in w.iter().enumerate() {
                if wj > 0.0 {
                    c[0] += wj * p_cols[j][0];
                    c[1] += wj * p_cols[j][1];
                    c[2] += wj * p_cols[j][2];
                }
            }
            let lab = linear_srgb_to_oklab(c);
            let jac = oklab_jacobian(c);
            let sw_base = am.sqrt();
            for ch in 0..3 {
                let sw = if ch == 0 { sw_base } else { sw_base * cw };
                let jc = jac[ch][0] * c[0] + jac[ch][1] * c[1] + jac[ch][2] * c[2];
                let rhs_val = sw * (jc - lab[ch] + target_lab[ch]);
                for j in 0..k {
                    let col = p_cols[j];
                    row[j] = sw * (jac[ch][0] * col[0] + jac[ch][1] * col[1] + jac[ch][2] * col[2]);
                }
                add_row(&mut g, &mut h, &row, rhs_val);
            }
        }
        for p in 0..k {
            for q in 0..p {
                g[p * k + q] = g[q * k + p];
            }
        }
        design::solve_simplex_qp_warm_into(&g, &h, k, Some(&w), COLOUR_GN_QP_TOL2, &mut w_cand);
        let f_cand = eval_obj(&w_cand);
        let mut accepted = false;
        let mut diff2 = 0.0;
        if f_cand < f_cur {
            for j in 0..k {
                let d = w_cand[j] - w[j];
                diff2 += d * d;
            }
            w.copy_from_slice(&w_cand);
            f_cur = f_cand;
            accepted = true;
        } else {
            for &step in &[0.5f64, 0.25, 0.125] {
                for j in 0..k {
                    w_try[j] = (1.0 - step) * w[j] + step * w_cand[j];
                }
                let f_try = eval_obj(&w_try);
                if f_try < f_cur {
                    for j in 0..k {
                        let d = w_try[j] - w[j];
                        diff2 += d * d;
                    }
                    w.copy_from_slice(&w_try);
                    f_cur = f_try;
                    accepted = true;
                    break;
                }
            }
        }
        if !accepted || diff2 < COLOUR_GN_TOL2 {
            break;
        }
    }

    w.into_iter().map(|v| v as f32).collect()
}

/// `pos` put together (`merge`), taken from the last few when nothing it depends on but the
/// codebook has changed; what has changed solves only the cells that now show something else. The
/// codebook counts by its size: a design can ask for more entries than the one before
/// (`design::codebook_for`).
fn kept_merge(pos: &Position, pictures: &[&flat::Picture], lamp_mm: V3, opts: &Options, resp: &Responses, preset: &DiscGeometryPreset, told: Told<'_>) -> Result<Arc<Merged>, String> {
    const KEEP: usize = 16;
    type Kept = (String, String, Arc<Merged>);
    static CACHE: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
    // Names, ids and crops change nothing that is solved.
    let same = Position { id: String::new(), name: String::new(), crops: vec![], ..pos.clone() };
    let same = Position {
        items: same
            .items
            .into_iter()
            .map(|i| match i {
                model3d::Item::Model(o) => model3d::Item::Model(SceneObject { id: String::new(), name: String::new(), ..o }),
                model3d::Item::Picture(p) => model3d::Item::Picture(model3d::SceneImage { id: String::new(), name: String::new(), made: None, ..p }),
            })
            .collect(),
        ..same
    };
    let modified: Vec<_> = pos.items.iter().flat_map(model3d::Item::paths).map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok()).collect();
    let light = serde_json::to_string(&(pos.phi_deg, tilt_of(pos), pos.neutral, lamp_mm, opts.distance_mm, opts.grid, opts.stride, preset, resp.options)).map_err(internal)?;
    let all = serde_json::to_string(&(same, modified, opts.max_dark_duty_cycle, opts.max_light_duty_cycle)).map_err(internal)?;
    let before = {
        let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = cache.iter().find(|c| c.0 == light && c.1 == all) {
            return Ok(c.2.clone());
        }
        cache.iter().rev().find(|c| c.0 == light).map(|c| c.2.clone())
    };
    let merged = Arc::new(merge(pos, pictures, lamp_mm, opts, resp, preset, before.as_deref().map(|m| &m.views), told)?);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= KEEP {
        cache.remove(0);
    }
    cache.push((light, all, merged.clone()));
    Ok(merged)
}

/// Solve every position and lay them out on the disc.
///
/// Where two positions want the same cell, the later one wins. Within a position everything is
/// put together first (`merge`), the higher in its list over the lower.
pub fn solve(scene: &Scene, opts: &Options, cb: &Codebook, resp: &Responses, preset: &DiscGeometryPreset) -> Result<Solution, String> {
    solve_telling(scene, opts, cb, resp, preset, &|_| {})
}

/// `solve`, saying how far it is. What is kept from before is passed over at once.
pub fn solve_telling(scene: &Scene, opts: &Options, cb: &Codebook, resp: &Responses, preset: &DiscGeometryPreset, told: Told<'_>) -> Result<Solution, String> {
    // The design says where the lamp and the eye are; the options only fill in what it leaves out.
    let fine = opts.grid.clamp(64, 1024);
    let stride = if opts.stride > 1 && fine % opts.stride == 0 && fine / opts.stride >= 32 { opts.stride } else { 1 };
    let opts = Options { grid: fine / stride, stride, ..opts.clone() };
    // A position may be looked at under a lamp, and from a distance, of its own.
    let lit = |pos: &Position| {
        let distance_mm = [pos.distance_mm, scene.distance_mm].into_iter().flatten().find(|d| d.is_finite() && *d > 0.0).unwrap_or(opts.distance_mm);
        (pos.lamp_mm.or(scene.lamp_mm).unwrap_or(LAMP_MM), Options { distance_mm, ..opts.clone() })
    };
    let positions = positions(scene);
    let pos_crops: Vec<flat::PositionCrop> = positions
        .iter()
        .map(|p| flat::PositionCrop::load(p, preset.outer_radius_mm, Some(1024)))
        .collect::<Result<_, _>>()?;
    // Pictures are looked at the solve grid's size.
    let pictures = flat::pictures(&positions, Some(1024))?;
    if pictures.is_empty() && !positions.iter().any(moves) {
        return Err(say!("holo.previewEmpty"));
    }
    let (n, k) = (opts.grid, resp.options);
    // None on a CD, where what is dark depends on the place (`darkest_at`).
    let bg = design::background_entry(cb);
    let mut weights = vec![0.0f32; n * n * k];
    if let Some(bg) = bg {
        weights.chunks_exact_mut(k).for_each(|cell| cell[bg] = 1.0);
    }
    let fine_cell = |c: usize| (c / n * stride) * fine + c % n * stride;
    let across = 2.0 * preset.outer_radius_mm;
    let at_mm = |c: usize| {
        let (x, y) = cell_at(c, &opts);
        (x * across, y * across)
    };
    let kept = |at: usize, x: f64, y: f64| pos_crops[at].kept(x, y);
    // On a CD, finding what is dark at each place comes after.
    let solving = if bg.is_none() { 0.8 } else { 1.0 };
    let mut taken = vec![false; n * n];
    let has_flat = pictures.iter().any(|p| !p.colour);
    let mut flat_owner = vec![0u8; if has_flat { n * n } else { 0 }];
    // The first to claim a cell keeps it: later positions cover earlier ones, by design.
    for (at, pos) in positions.iter().enumerate().rev() {
        // They are listed position by position.
        let first = pictures.partition_point(|p| p.at < at);
        let mine: Vec<&flat::Picture> = pictures[first..].iter().take_while(|p| p.at == at).collect();
        if mine.is_empty() && !moves(pos) {
            continue;
        }
        let (lamp, seen) = lit(pos);
        // Each position counts alike. In it, what is in colour takes far less than what moves.
        let (nth, all) = ((positions.len() - 1 - at) as f64, positions.len() as f64);
        let told = stretch(told, solving * nth / all, solving * (nth + 1.0) / all);
        let colour = mine.iter().any(|p| p.colour);
        let put = if !colour { 1.0 } else if moves(pos) { 0.9 } else { 0.0 };
        let merged = kept_merge(pos, &mine, lamp, &seen, resp, preset, &stretch(&told, 0.0, put))?;
        let mut coloured: HashMap<usize, Vec<(usize, f64, f64, [f32; 3])>> = HashMap::new();
        for (c, shows) in merged.shows.iter().enumerate() {
            let (x, y) = at_mm(c);
            if *shows == Shows::Nothing || taken[c] || !kept(at, x, y) {
                continue;
            }
            taken[c] = true;
            match *shows {
                Shows::Picture(i) if mine[i].colour => {
                    let rgb = mine[i].colour_covered(x / across, y / across).ok_or_else(|| internal("a colour picture's cell it does not cover"))?;
                    coloured.entry(i).or_default().push((c, x, y, rgb));
                }
                Shows::Picture(i) => flat_owner[c] = (first + i) as u8 + 1,
                Shows::Views => {
                    let j = merged.views.cells.binary_search(&(c as u32)).map_err(|_| internal("a cell left unsolved"))?;
                    weights[c * k..(c + 1) * k].copy_from_slice(&merged.views.weights[j * k..(j + 1) * k]);
                }
                Shows::Nothing => {}
            }
        }
        let pieces = coloured.len() as f64;
        for (piece, (i, cells)) in coloured.into_iter().enumerate() {
            let told = stretch(&told, put + (1.0 - put) * piece as f64 / pieces, put + (1.0 - put) * (piece + 1) as f64 / pieces);
            let pic = mine[i];
            let fixed_poses = colour_poses(&seen, lamp, pos.phi_deg.to_radians());
            let look = spin_look(lamp);
            let exposure = pic.exposure.unwrap_or(DEFAULT_PICTURE_EXPOSURE).max(0.0);
            let Some(model3d::Item::Picture(image)) = pos.items.get(pic.rank) else { return Err(internal("a picture outside its group")) };
            let known = colour_cells(image, pos, lamp, &seen, fine, preset, k)?;
            let mut held = known.lock().unwrap_or_else(|e| e.into_inner());
            let missing: Vec<_> = cells.iter().filter(|c| !held.contains_key(&(fine_cell(c.0) as u32))).copied().collect();
            drop(held);
            let done = counting(&told, missing.len());
            let solved_cells: Vec<(u32, Box<[(u16, f32)]>)> = missing
                .par_iter()
                .map(|&(c, x, y, rgb)| {
                    let w = if pos.spin {
                        let spin_poses = colour_poses(&seen, lamp, spin_angle(x, y, look));
                        solve_colour_cell(x, y, rgb, exposure, &spin_poses, resp)
                    } else {
                        solve_colour_cell(x, y, rgb, exposure, &fixed_poses, resp)
                    };
                    done();
                    (fine_cell(c) as u32, w.iter().enumerate().filter(|(_, &v)| v != 0.0).map(|(i, &v)| (i as u16, v)).collect())
                })
                .collect();
            held = known.lock().unwrap_or_else(|e| e.into_inner());
            held.extend(solved_cells);
            for &(c, ..) in &cells {
                let cell = &mut weights[c * k..(c + 1) * k];
                cell.fill(0.0);
                for &(i, v) in held[&(fine_cell(c) as u32)].iter() {
                    cell[i as usize] = v;
                }
            }
        }
    }
    // How a position with anything moving is seen as it is tilted.
    let sweep_of = |at: usize| -> Option<Vec<(V3, V3)>> {
        let pos = &positions[at];
        let (lamp, seen) = lit(pos);
        moves(pos).then(|| poses_across(&seen, lamp, tilt_of(pos), pos.phi_deg.to_radians()))
    };
    if bg.is_none() {
        let sweeps: Vec<_> = (0..positions.len()).map(sweep_of).collect();
        weights.par_chunks_exact_mut(k).enumerate().filter(|(c, _)| !taken[*c]).for_each(|(c, cell)| {
            let (x, y) = at_mm(c);
            // Dark for the positions that look at this place, or for all when none does.
            let looked_at = |at: &usize| kept(*at, x, y);
            let any = (0..positions.len()).any(|at| looked_at(&at));
            let poses = (0..positions.len()).filter(|at| !any || looked_at(at)).flat_map(|at| {
                let (lamp, seen) = lit(&positions[at]);
                let angle = if positions[at].spin { spin_angle(x, y, spin_look(lamp)) } else { positions[at].phi_deg.to_radians() };
                let still = colour_poses(&seen, lamp, angle).map(|p| p.0);
                still.into_iter().chain(sweeps[at].iter().flatten().copied())
            });
            cell[darkest_at(x, y, poses, resp)] = 1.0;
        });
    }
    // Bare cells a moving position keeps take what is darkest over its sweep: 0xA7 glows at high g_t.
    for at in 0..positions.len() {
        let Some(bg) = bg else { break };
        let Some(poses) = sweep_of(at) else { continue };
        let (t_bg, _) = darkest_background(&pos_crops[at], &poses, resp, preset);
        if t_bg == bg {
            continue;
        }
        for c in 0..n * n {
            let (x, y) = at_mm(c);
            if !taken[c] && kept(at, x, y) {
                let cell = &mut weights[c * k..(c + 1) * k];
                cell.fill(0.0);
                cell[t_bg] = 1.0;
            }
        }
    }
    let flat_pictures = if has_flat { pictures.iter().map(|p| (p.id.clone(), p.phi_rad)).collect() } else { vec![] };
    let flat = Arc::new(flat::FlatOwners { grid: n, owner: flat_owner, pictures: flat_pictures });
    Ok(Solution { solved: Arc::new(Solved { grid: n, options: k, weights, error: 0.0 }), flat })
}

/// A colour picture's solved cells, by cell of the full grid, kept between solves: they depend
/// on nothing but the picture, its position's turn and spin, the lamp, the eye and the disc, so a
/// crop, an order or another item changed leaves them as they are. Only what is solved is kept.
type ColourCells = Arc<Mutex<HashMap<u32, Box<[(u16, f32)]>>>>;

#[allow(clippy::too_many_arguments)]
fn colour_cells(image: &model3d::SceneImage, pos: &Position, lamp: V3, opts: &Options, fine: usize, preset: &DiscGeometryPreset, options: usize) -> Result<ColourCells, String> {
    const KEEP: usize = 4;
    static CACHE: Mutex<Vec<(String, ColourCells)>> = Mutex::new(Vec::new());
    let modified = std::fs::metadata(&image.layer.path).and_then(|m| m.modified()).ok();
    let same = model3d::SceneImage { id: String::new(), name: String::new(), made: None, ..image.clone() };
    let key = serde_json::to_string(&(same, modified, pos.phi_deg, pos.spin, lamp, opts.distance_mm, fine, preset, options)).map_err(internal)?;
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = cache.iter().position(|c| c.0 == key) {
        // Most recently used last, so the oldest goes first.
        let hit = cache.remove(i);
        cache.push(hit.clone());
        return Ok(hit.1);
    }
    if cache.len() >= KEEP {
        cache.remove(0);
    }
    let cells = ColourCells::default();
    cache.push((key, cells.clone()));
    Ok(cells)
}

/// The solved weights for drawing on the graphics card: `[grid u32][options u32]`, then
/// `ceil(options / 4)` layers of `grid * grid` RGBA bytes, one byte per option.
/// After them one more layer: what `flat::Flat::preview_layer` gives, or nothing where it is
/// empty (no flat positions).
pub fn weight_layers(s: &Solved, flat: &[u8]) -> Vec<u8> {
    let (n, k) = (s.grid, s.options);
    let layers = k.div_ceil(4);
    let mut out = Vec::with_capacity(8 + layers * n * n * 4);
    out.extend_from_slice(&(n as u32).to_le_bytes());
    out.extend_from_slice(&(k as u32).to_le_bytes());
    for l in 0..layers {
        for cell in s.weights.chunks_exact(k) {
            for c in 0..4 {
                out.push(cell.get(l * 4 + c).map_or(0, |w| (w * 255.0).round().clamp(0.0, 255.0) as u8));
            }
        }
    }
    if flat.len() == n * n * 4 {
        out.extend_from_slice(flat);
    } else {
        out.resize(out.len() + n * n * 4, 0);
    }
    out
}

/// What every option looks like, for drawing on the graphics card: `[options u32][gt u32][gr u32]
/// [groove u32][carve levels u32]` and `[g max f32][groove spread f32][leak f32]`, the responses as RGB
/// floats ordered option, gt, gr, then the carve page's bytes at each level
/// (`design::carve_looks`) the same way, then the groove's rainbow by `|g_r|` at `g_t = 0`.
///
/// Looks are shares of the white of their place, as the solver has them (`Responses::shown`).
pub fn response_tables(resp: &Responses, carve: &[Vec<[f32; 3]>], pitch_um: f64) -> Vec<u8> {
    const GROOVE: usize = 512;
    let mut out = Vec::new();
    for v in [resp.options, resp.gt_bins, resp.gr_bins, GROOVE, carve.len()] {
        out.extend_from_slice(&(v as u32).to_le_bytes());
    }
    for v in [design::G_MAX as f32, design::GROOVE_SOURCE as f32, resp.leak as f32] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    let mut put = |p: [f32; 3]| p.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
    for looks in resp.rgb.iter().chain(carve) {
        looks.iter().enumerate().for_each(|(i, p)| put(resp.shown(i / resp.gr_bins, *p)));
    }
    (0..GROOVE).for_each(|i| put(design::groove_rainbow(i as f64 / (GROOVE - 1) as f64 * design::G_MAX, pitch_um)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::reference_preset;
    use model3d::{Item, SceneImage};

    #[test]
    fn colour_cells_are_kept_between_solves_and_coarse_looks_share_them() {
        let preset = reference_preset();
        let shared = design::shared_codebook(0.1333);
        let dir = std::env::temp_dir().join(format!("holo-colour-cells-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::RgbImage::from_fn(32, 32, |x, y| image::Rgb([(x * 8) as u8, (y * 8) as u8, 200]));
        let (seen, fresh) = (dir.join("seen.png"), dir.join("fresh.png"));
        img.save(&seen).unwrap();
        img.save(&fresh).unwrap();
        let across = 2.0 * preset.outer_radius_mm;
        let picture = |path: &std::path::Path| SceneImage {
            id: "p".into(), name: "p".into(), width: 32, height: 32, colour: true, exposure: None, text: None, visible: true, made: None, frames: vec![],
            layer: crate::artwork::Layer { path: path.to_string_lossy().into(), y: -40.0 / across, size: 40.0 / across, ..crate::artwork::Layer::plain() },
        };
        let at = |path: &std::path::Path, crop_deg: f64| Scene::of(vec![pos("0", 0.0, crop_deg).holding(vec![Item::Picture(picture(path))])]);
        let opts = |stride| Options { grid: 128, stride, ..Default::default() };
        let run = |sc: &Scene, stride| solve(sc, &opts(stride), &shared.0, &shared.1, &preset).unwrap().solved;

        // A coarse look is the full grid's every fourth cell.
        let coarse = run(&at(&seen, 20.0), 4);
        let full = run(&at(&seen, 20.0), 1);
        let k = full.options;
        assert_eq!(coarse.grid, 32);
        let mut compared = 0;
        for c in 0..32 * 32 {
            let f = (c / 32 * 4) * 128 + c % 32 * 4;
            let (a, b) = (&coarse.weights[c * k..(c + 1) * k], &full.weights[f * k..(f + 1) * k]);
            assert_eq!(a, b, "coarse cell {c} differs from full cell {f}");
            // The corner is off the disc, so bare.
            compared += usize::from(a != &coarse.weights[..k]);
        }
        assert!(compared > 20, "the picture must cover some coarse cells: {compared}");

        // A wider crop solves only what it opens, and comes out as a fresh solve does.
        let reused = run(&at(&seen, 60.0), 1);
        let solved = run(&at(&fresh, 60.0), 1);
        assert_eq!(reused.weights, solved.weights);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_animation_shows_each_frame_at_its_own_end_of_the_tilt() {
        let preset = reference_preset();
        let shared = design::shared_codebook(0.1333);
        let dir = std::env::temp_dir().join(format!("holo-animation-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A bar on the left, then a bar on the right.
        let bar = |left: bool| image::GrayImage::from_fn(32, 32, |x, _| image::Luma([if (x < 16) == left { 255 } else { 0 }]));
        let (a, b) = (dir.join("a.png"), dir.join("b.png"));
        bar(true).save(&a).unwrap();
        bar(false).save(&b).unwrap();
        let across = 2.0 * preset.outer_radius_mm;
        let first = crate::artwork::Layer { path: a.to_string_lossy().into(), y: -40.0 / across, size: 28.0 / across, ..crate::artwork::Layer::plain() };
        let second = crate::artwork::Layer { path: b.to_string_lossy().into(), ..first.clone() };
        let animation = SceneImage {
            id: "p".into(), name: "p".into(), width: 32, height: 32, colour: false, exposure: None, text: None, visible: true, made: None,
            frames: vec![model3d::Frame { id: "f".into(), name: "b".into(), width: 32, height: 32, layer: second }],
            layer: first,
        };
        let sc = Scene::of(vec![pos("0", 0.0, 30.0).holding(vec![Item::Picture(animation)])]);
        let opts = Options { grid: 128, ..Default::default() };
        let sol = solve(&sc, &opts, &shared.0, &shared.1, &preset).unwrap();
        assert!(sol.flat.pictures.is_empty(), "an animation is not carved flat");
        // Left and right halves of the bar's box, at each end of the sweep.
        let halves = |t: f64| {
            let (e, l) = pose_at(&opts, LAMP_MM, DEFAULT_TILT_DEG, t, 0.0);
            let px = super::super::lightfield::render_float(&sol.solved, &shared.1, &preset, e, l, 128, false);
            let (mut left, mut right) = (0.0, 0.0);
            for iy in 0..16 {
                for ix in 0..32 {
                    let (x, y) = (-13.0 + 26.0 * ix as f64 / 31.0, -52.0 + 24.0 * iy as f64 / 15.0);
                    let (u, v) = (((x / across + 0.5) * 128.0) as usize, ((y / across + 0.5) * 128.0) as usize);
                    let l = super::super::lightfield::luma(px[v.min(127) * 128 + u.min(127)]) as f64;
                    if x < -1.0 { left += l } else if x > 1.0 { right += l }
                }
            }
            (left, right)
        };
        let (l0, r0) = halves(0.0);
        let (l1, r1) = halves(1.0);
        assert!(l0 > 1.5 * r0, "first frame at one end: left {l0:.2}, right {r0:.2}");
        assert!(r1 > 1.5 * l1, "last frame at the other: left {l1:.2}, right {r1:.2}");
        // A spinning position solves no animation: it carves the first frame as a still.
        let mut spinning = sc.clone();
        spinning.positions[0].spin = true;
        let still = solve(&spinning, &opts, &shared.0, &shared.1, &preset).unwrap();
        assert_eq!(still.flat.pictures.len(), 1, "carved flat, not dropped");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// What was solved with one codebook is never taken for the other: a model, an animation and a
    /// colour picture, with the dead-zone carriers turned on and off again.
    #[test]
    fn turning_dead_zone_carriers_on_and_off_solves_everything_afresh() {
        let preset = reference_preset();
        let dir = std::env::temp_dir().join(format!("holo-carriers-toggle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("p.png");
        image::RgbImage::from_fn(16, 16, |x, y| image::Rgb([(x * 16) as u8, (y * 16) as u8, 180])).save(&path).unwrap();
        let across = 2.0 * preset.outer_radius_mm;
        let layer = crate::artwork::Layer { path: path.to_string_lossy().into(), y: -40.0 / across, size: 28.0 / across, ..crate::artwork::Layer::plain() };
        let picture = |colour: bool, frames: Vec<model3d::Frame>| {
            Item::Picture(SceneImage { id: "p".into(), name: "p".into(), width: 16, height: 16, colour, exposure: None, text: None, visible: true, made: None, frames, layer: layer.clone() })
        };
        let frame = model3d::Frame { id: "f".into(), name: "f".into(), width: 16, height: 16, layer: crate::artwork::Layer { invert: true, ..layer.clone() } };
        let off = Scene::of(vec![
            pos("0", 0.0, 30.0).holding(vec![Item::Model(star(0.0, 41.0))]),
            pos("1", 90.0, 30.0).holding(vec![picture(false, vec![frame])]),
            pos("2", 180.0, 30.0).holding(vec![picture(true, vec![])]),
        ]);
        let on = Scene { dead_zone_carriers: true, ..off.clone() };
        let opts = Options { grid: 64, ..Default::default() };
        let look = |sc: &Scene| {
            let cb = design::codebook_for(sc, &reference_preset());
            let sol = solve(sc, &opts, &cb.0, &cb.1, &preset).unwrap();
            assert_eq!(sol.solved.weights.len(), 64 * 64 * cb.1.options);
            for cell in sol.solved.weights.chunks_exact(cb.1.options) {
                let sum: f32 = cell.iter().sum();
                assert!((sum - 1.0).abs() < 1e-3, "a cell's shares add up to {sum}");
            }
            sol.solved.weights.clone()
        };
        let before = look(&off);
        look(&on);
        assert!(look(&off) == before, "turned off again, the design is as it was");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_animation_frame_shows_where_it_is_placed_on_its_own() {
        let preset = reference_preset();
        let shared = design::shared_codebook(0.1333);
        let dir = std::env::temp_dir().join(format!("holo-frame-place-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let white = dir.join("w.png");
        image::GrayImage::from_pixel(16, 16, image::Luma([255])).save(&white).unwrap();
        let across = 2.0 * preset.outer_radius_mm;
        // The same square twice, the second frame moved 26 mm to the right on its own.
        let first = crate::artwork::Layer { path: white.to_string_lossy().into(), x: -13.0 / across, y: -40.0 / across, size: 16.0 / across, ..crate::artwork::Layer::plain() };
        let second = crate::artwork::Layer { x: 13.0 / across, ..first.clone() };
        let animation = SceneImage {
            id: "p".into(), name: "p".into(), width: 16, height: 16, colour: false, exposure: None, text: None, visible: true, made: None,
            frames: vec![model3d::Frame { id: "f".into(), name: "w".into(), width: 16, height: 16, layer: second }],
            layer: first,
        };
        let sc = Scene::of(vec![pos("0", 0.0, 30.0).holding(vec![Item::Picture(animation)])]);
        let opts = Options { grid: 128, ..Default::default() };
        let sol = solve(&sc, &opts, &shared.0, &shared.1, &preset).unwrap();
        // Light in the 12 mm boxes round each frame's centre.
        let boxes = |t: f64| {
            let (e, l) = pose_at(&opts, LAMP_MM, DEFAULT_TILT_DEG, t, 0.0);
            let px = super::super::lightfield::render_float(&sol.solved, &shared.1, &preset, e, l, 128, false);
            let light = |cx: f64| {
                let mut sum = 0.0;
                for iy in 0..12 {
                    for ix in 0..12 {
                        let (x, y) = (cx - 6.0 + ix as f64, -46.0 + iy as f64);
                        let (u, v) = (((x / across + 0.5) * 128.0) as usize, ((y / across + 0.5) * 128.0) as usize);
                        sum += super::super::lightfield::luma(px[v.min(127) * 128 + u.min(127)]) as f64;
                    }
                }
                sum
            };
            (light(-13.0), light(13.0))
        };
        let (a0, b0) = boxes(0.0);
        let (a1, b1) = boxes(1.0);
        assert!(a0 > 1.5 * b0, "first frame in its own place at one end: {a0:.2} against {b0:.2}");
        assert!(b1 > 1.5 * a1, "second frame in its own place at the other: {b1:.2} against {a1:.2}");
        std::fs::remove_dir_all(&dir).ok();
    }

    fn star(x: f64, y: f64) -> SceneObject {
        SceneObject {
            id: format!("{x},{y}"), path: model3d::BUILTIN_SAMPLE_PATH.into(), name: "s".into(), visible: true,
            position_mm: [x, y, 6.0], rotation_deg: [0.0; 3], scale_mm: [22.0; 3], style: ink::Style::default(),
            motion: model3d::Motion::default(),
        }
    }

    fn pos(id: &str, phi_deg: f64, crop_deg: f64) -> Position {
        Position {
            id: id.into(),
            name: String::new(),
            phi_deg,
            crops: vec![model3d::Crop::sector(crop_deg, model3d::CropSide::Both, 0.0)],
            neutral: None, spin: false, tilt_deg: 0.0, lamp_mm: None, distance_mm: None,
            items: vec![],
        }
    }

    /// Positions "0", "1", ... at `phis`, each holding the models placed at it, top first.
    fn spread(phis: &[f64], placed: Vec<(&str, SceneObject)>) -> Scene {
        let positions = phis
            .iter()
            .enumerate()
            .map(|(i, &phi_deg)| {
                let id = i.to_string();
                let mine = placed.iter().filter(|(at, _)| *at == id).map(|(_, o)| Item::Model(o.clone())).collect();
                pos(&id, phi_deg, 30.0).holding(mine)
            })
            .collect();
        Scene::of(positions)
    }

    /// Every model at the first position.
    fn scene(phis: &[f64], objects: Vec<SceneObject>) -> Scene {
        spread(phis, objects.into_iter().map(|o| ("0", o)).collect())
    }

    /// A cell of `weights` at (`x`, `y`) on a disc with no `leak`, for an eye used to the place.
    fn adapted_look(weights: &[f32], x: f64, y: f64, (eye, lamp): (V3, V3), resp: &Responses) -> [f64; 3] {
        let (gt, gr) = scene::g_at(&scene::Scene { light_mm: lamp, camera_mm: eye, ..Default::default() }, x, y);
        let mut c = [0.0f64; 3];
        for (j, w) in weights.iter().enumerate() {
            c.iter_mut().zip(resp.adapted(j, gt, gr)).for_each(|(c, v)| *c += (*w * v) as f64);
        }
        c
    }

    fn luma_of(c: [f64; 3]) -> f64 {
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    /// A CD at the usual lamp: colours come out close, for an eye used to the place, anywhere the
    /// designer says colour works there (`COLOUR_REACH_CD` in `usability.ts`), and black is dark.
    #[test]
    fn cd_colours_come_close_wherever_the_zones_show_them() {
        let preset = crate::preset::cd_test_preset();
        let shared = design::book(preset.media, preset.bit_um(), false);
        let resp = &shared.1;
        let opts = Options::default();
        let poses = colour_poses(&opts, LAMP_MM, 0.0);
        let (eye, lamp) = poses[0].0;
        let sc = scene::Scene { light_mm: lamp, camera_mm: eye, ..Default::default() };
        let seen = |x: f64, y: f64, rgb: [f32; 3]| adapted_look(&solve_colour_cell(x, y, rgb, 1.0, &poses, resp), x, y, (eye, lamp), resp);
        let mut places = 0;
        for r in [30.0f64, 41.0, 52.0] {
            for deg in (0..360).step_by(10) {
                let (x, y) = (r * (deg as f64).to_radians().sin(), -r * (deg as f64).to_radians().cos());
                let (gt, gr) = scene::g_at(&sc, x, y);
                if gt.abs() < 0.15 || gr.abs() > 0.3 {
                    continue;
                }
                places += 1;
                let soft = [[200.0f32, 150.0, 120.0], [120.0, 160.0, 200.0], [150.0, 190.0, 130.0], [128.0; 3], [230.0; 3]];
                let error = |rgb: [f32; 3]| {
                    let (a, b) = (linear_srgb_to_oklab(seen(x, y, rgb)), linear_srgb_to_oklab(rgb.map(srgb_to_linear)));
                    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
                };
                let mean = soft.into_iter().map(error).sum::<f64>() / soft.len() as f64;
                assert!(mean < 0.1, "{mean:.3} off at |g_t| {:.2}", gt.abs());
                let (white, black) = (luma_of(seen(x, y, [255.0; 3])), luma_of(seen(x, y, [0.0; 3])));
                assert!(white > 2.5 * black, "white {white:.2}, black {black:.2} at |g_t| {:.2}", gt.abs());
            }
        }
        assert!(places > 20, "{places}");
    }

    /// The page draws a CD as it was solved: white near white, black well under it, nothing lit
    /// where no light comes back.
    #[test]
    fn cd_tables_show_what_was_solved() {
        let preset = crate::preset::cd_test_preset();
        let shared = design::book(preset.media, preset.bit_um(), false);
        let resp = &shared.1;
        let carve = design::carve_looks(preset.media, preset.bit_um());
        let floats: Vec<f32> = response_tables(resp, &carve, preset.base_pitch_um)[20..].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        assert_eq!(floats[2], 0.0, "no leak on a CD");
        let look = |option: usize, gt: f64| {
            let row = (gt / design::G_MAX * (resp.gt_bins - 1) as f64).round() as usize;
            let at = 3 + ((option * resp.gt_bins + row) * resp.gr_bins) * 3;
            [0, 1, 2].map(|c| floats[at + c] as f64)
        };
        let poses = colour_poses(&Options::default(), LAMP_MM, 0.0);
        let (eye, lamp) = poses[0].0;
        for (x, y) in [(0.0, -41.0), (0.0, 41.0), (25.0, -35.0), (-25.0, -35.0)] {
            let gt = scene::g_at(&scene::Scene { light_mm: lamp, camera_mm: eye, ..Default::default() }, x, y).0.abs();
            let seen = |rgb: [f32; 3]| {
                let w = solve_colour_cell(x, y, rgb, 1.0, &poses, resp);
                luma_of([0, 1, 2].map(|c| w.iter().enumerate().map(|(j, w)| *w as f64 * look(j, gt)[c]).sum()))
            };
            let (white, black) = (seen([255.0; 3]), seen([0.0; 3]));
            assert!((0.4..=1.1).contains(&white) && white > 2.5 * black, "|g_t| {gt:.2}: white {white:.2}, black {black:.2}");
        }
        assert!((0..resp.options).all(|j| luma_of(look(j, 0.0)) < 0.05), "the dead zone stays dark");
        let dvd = design::book(crate::media::Media::Dvd, 0.1333, false);
        assert!(dvd.1.rgb[0].iter().enumerate().all(|(i, p)| dvd.1.shown(i / dvd.1.gr_bins, *p) == *p), "a DVD is drawn as it is");
    }

    /// A model on a CD stands out from the disc around it, though nothing there is truly dark.
    #[test]
    fn cd_model_stands_out_from_its_background() {
        let (lit, mid, back) = cd_star();
        println!("lit {lit:.3}, middling {mid:.3}, background {back:.3}");
        assert!(lit > 2.5 * back, "lit {lit:.3}, background {back:.3}");
        assert!(mid > 1.5 * back, "middling {mid:.3}, background {back:.3}");
    }

    /// How bright a star's highlights, its middling parts and the disc around it come out on a CD.
    fn cd_star() -> (f64, f64, f64) {
        let preset = crate::preset::cd_test_preset();
        let shared = design::book(preset.media, preset.bit_um(), false);
        let opts = Options { grid: 128, ..Default::default() };
        let sol = solve(&scene(&[0.0], vec![star(0.0, 41.0)]), &opts, &shared.0, &shared.1, &preset).unwrap();
        let pose = eye_and_lamp(&opts, LAMP_MM, 0.0, 0.0);
        let (mut star, mut around) = (vec![], vec![]);
        for (i, cell) in sol.solved.weights.chunks_exact(sol.solved.options).enumerate() {
            let at = |i: usize| ((i as f64 + 0.5) / opts.grid as f64 - 0.5) * 2.0 * preset.outer_radius_mm;
            let (x, y) = (at(i % opts.grid), at(i / opts.grid));
            let luma = luma_of(adapted_look(cell, x, y, pose, &shared.1));
            match x.hypot(y + 41.0) {
                d if d < 10.0 => star.push(luma),
                d if d > 14.0 && d < 17.0 && (preset.inner_radius_mm..preset.outer_radius_mm).contains(&x.hypot(y)) => around.push(luma),
                _ => {}
            }
        }
        let share = |v: &mut Vec<f64>, p: f64| {
            v.sort_by(f64::total_cmp);
            v[(v.len() as f64 * p) as usize]
        };
        (share(&mut star, 0.9), share(&mut star, 0.5), share(&mut around, 0.5))
    }

    /// Frames made of a model show in every view what the model does.
    #[test]
    fn a_model_made_into_frames_looks_the_same() {
        let dir = std::env::temp_dir().join(format!("holo-model-frames-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let preset = reference_preset();
        let opts = Options::default();
        let o = SceneObject { motion: slide(6.0), ..star(4.0, 41.0) };
        let made = model_frames(&o, &preset).unwrap().unwrap();
        assert_eq!(made.frames.len(), VIEWS);
        let models = drawn(&pos("0", 90.0, 90.0).holding(vec![Item::Model(o.clone())]), &opts, &preset);
        for v in [0, VIEWS / 2, VIEWS - 1] {
            let path = dir.join(format!("{v}.png"));
            made.frames[v].save(&path).unwrap();
            let layer = crate::artwork::Layer { path: path.to_string_lossy().into(), x: made.x, y: made.y, size: made.size, pixelated: true, ..crate::artwork::Layer::plain() };
            let frame = flat::frame_shown(&layer, 90f64.to_radians(), opts.grid, &preset).unwrap();
            let (mut inside, mut off, mut light) = (0, 0, 0.0f64);
            for (m, f) in models[v].iter().zip(&frame).filter(|(m, f)| m[1] == 1.0 || f[1] == 1.0) {
                if m[1] < 1.0 || f[1] < 1.0 {
                    off += 1;
                } else {
                    inside += 1;
                    light += (m[0] - f[0]).abs() as f64;
                }
            }
            assert!(inside > 500 && off * 5 < inside, "view {v}: {off} at the edge of {inside}");
            assert!(light / (inside as f64) < 0.01, "view {v}: light off by {:.3}", light / inside as f64);
        }
        assert_eq!(model_frames(&star(0.0, 41.0), &preset).unwrap().unwrap().frames.len(), 2);
        assert!(model_frames(&star(400.0, 0.0), &preset).unwrap().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What is hidden is as if it were not there: a picture, an animation and a model.
    #[test]
    fn what_is_hidden_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("holo-hidden-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("w.png");
        image::GrayImage::from_pixel(16, 16, image::Luma([255])).save(&path).unwrap();
        let layer = crate::artwork::Layer { path: path.to_string_lossy().into(), y: -0.35, size: 0.3, ..crate::artwork::Layer::plain() };
        let frame = model3d::Frame { id: "f".into(), name: String::new(), width: 16, height: 16, layer: layer.clone() };
        let hidden = |frames| Item::Picture(SceneImage { id: "h".into(), name: String::new(), width: 16, height: 16, colour: false, exposure: None, text: None, visible: false, made: None, frames, layer: layer.clone() });
        let shown = Item::Model(star(0.0, 41.0));
        let all = |items| run(&Scene::of(vec![pos("0", 0.0, 90.0).holding(items)]), 96);
        let (with, without) = (all(vec![hidden(vec![]), hidden(vec![frame]), Item::Model(SceneObject { visible: false, ..star(3.0, 41.0) }), shown.clone()]), all(vec![shown]));
        assert!(with.solved.weights == without.solved.weights && with.flat.at(0.0, -0.35).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What the models of `pos` show in each view, all drawn together.
    fn drawn(pos: &Position, opts: &Options, preset: &DiscGeometryPreset) -> Vec<Vec<[f32; 2]>> {
        let models = pos.items.iter().filter_map(|i| match i {
            Item::Model(o) => Some((o, model3d::normalize_mesh(&model3d::load_mesh_or_builtin(&o.path).unwrap()).unwrap())),
            Item::Picture(_) => None,
        });
        let models = Moving::Models(models.collect());
        (0..VIEWS).map(|v| models.view(v, pos, opts, preset).into_owned()).collect()
    }

    /// A motion of `preset`, from the first of `samples` to the last.
    fn motion(preset: &str, samples: Vec<[f64; 16]>, vars: &[(&str, f64)]) -> model3d::Motion {
        let vars = vars.iter().map(|&(name, value)| model3d::MotionVar { name: name.into(), value }).collect();
        model3d::Motion { preset: preset.into(), matrix: vec![], samples, vars }
    }

    /// From `mm` to the left to as much to the right.
    fn slide(mm: f64) -> model3d::Motion {
        let at = |x: f64| [1.0, 0.0, 0.0, x, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        motion("slideX", vec![at(-mm), at(mm)], &[])
    }

    /// Turning to and fro gives a model its depth: what floats over the disc moves one way as the
    /// disc tilts, what is sunk in it the other, both by their height.
    #[test]
    fn a_turning_model_moves_by_its_height() {
        let preset = reference_preset();
        let opts = Options { grid: 256, ..Default::default() };
        let mm = 2.0 * preset.outer_radius_mm / opts.grid as f64;
        let turned = |deg: f64| {
            let (s, c) = deg.to_radians().sin_cos();
            [c, 0.0, s, 0.0, 0.0, 1.0, 0.0, 0.0, -s, 0.0, c, 0.0, 0.0, 0.0, 0.0, 1.0]
        };
        for z in [8.0, -8.0, 0.0] {
            let o = SceneObject { position_mm: [0.0, 41.0, z], scale_mm: [22.0, 22.0, 1.0], motion: motion("spinY", vec![turned(-14.0), turned(14.0)], &[]), ..star(0.0, 41.0) };
            let views = drawn(&pos("0", 0.0, 90.0).holding(vec![Item::Model(o)]), &opts, &preset);
            let middle = |v: &[[f32; 2]]| {
                let (sum, at) = v.iter().enumerate().fold((0.0, 0.0), |(s, a), (c, v)| (s + v[1] as f64, a + v[1] as f64 * (c % opts.grid) as f64));
                at / sum * mm
            };
            let (got, want) = (middle(&views[VIEWS - 1]) - middle(&views[0]), 2.0 * z * f64::to_radians(14.0).sin());
            assert!((got - want).abs() < 0.4, "z {z}: {got:.2} mm, not {want:.2}");
        }
    }

    /// A star sliding over a grey picture: where it leaves the picture bare, that shows as bright
    /// as it is carved beside it, and the rest of the picture is carved as ever.
    #[test]
    fn a_picture_shows_under_what_moves_as_bright_as_it_is_carved() {
        let dir = std::env::temp_dir().join(format!("holo-under-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("p.png");
        image::GrayImage::from_pixel(16, 16, image::Luma([200])).save(&path).unwrap();
        let preset = reference_preset();
        let across = 2.0 * preset.outer_radius_mm;
        let shared = design::shared_codebook(0.1333);
        let resp = &shared.1;
        let picture = Item::Picture(SceneImage {
            id: "pic".into(), name: "p".into(), width: 16, height: 16, colour: false, exposure: None, text: None, visible: true, made: None, frames: vec![],
            layer: crate::artwork::Layer { path: path.to_string_lossy().into(), y: -41.0 / across, size: 40.0 / across, ..crate::artwork::Layer::plain() },
        });
        let star = Item::Model(SceneObject { motion: slide(12.0), position_mm: [0.0, 41.0, 0.0], ..star(0.0, 41.0) });
        let p = pos("0", 0.0, 90.0).holding(vec![star, picture]);
        let opts = Options { grid: 128, ..Default::default() };
        let views = drawn(&p, &opts, &preset);
        let sol = solve(&Scene::of(vec![p]), &opts, &shared.0, resp, &preset).unwrap();
        let carved = design::carve_looks(preset.media, preset.bit_um());
        let (mut seen, mut want, mut flat) = (vec![], vec![], 0);
        for c in 0..128 * 128 {
            let (x, y) = cell_at(c, &opts);
            if sol.flat.at(x, y).is_some() {
                flat += 1;
                assert!(views.iter().all(|v| v[c][1] == 0.0), "carved only where the star never is");
            }
            // Under the star at one end of the sweep, bare at the other.
            if (views[0][c][1] - 1.0).abs() > 1e-6 || views[VIEWS - 1][c][1] > 0.0 || (y * across + 41.0).abs() > 6.0 {
                continue;
            }
            let (x, y) = (x * across, y * across);
            let (eye, lamp) = pose_at(&opts, LAMP_MM, DEFAULT_TILT_DEG, 1.0, 0.0);
            let (gt, gr) = scene::g_at(&scene::Scene { light_mm: lamp, camera_mm: eye, ..Default::default() }, x, y);
            let own = luma_of(adapted_look(&sol.solved.weights[c * resp.options..(c + 1) * resp.options], x, y, (eye, lamp), resp));
            seen.push((1.0 - resp.leak) * own + resp.leak * lightfield::luma(resp.adapted(resp.options - 1, gt, gr)) as f64);
            let at = 200.0 / 255.0 * (carved.len() - 1) as f64;
            let look = |i: usize| lightfield::luma(resp.adapted_look(&carved[i], gt, gr)) as f64;
            want.push(look(at as usize) + (look(at as usize + 1) - look(at as usize)) * at.fract());
        }
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        assert!(seen.len() > 20 && flat > 100, "{} cells under the star, {flat} beside it", seen.len());
        println!("under the star {:.3}, carved {:.3}", mean(&seen), mean(&want));
        assert!((mean(&seen) / mean(&want) - 1.0).abs() < 0.35, "under the star {:.3}, carved {:.3}", mean(&seen), mean(&want));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A model hides what is below it by its outline, its black parts with the rest, and only in
    /// its own position.
    #[test]
    fn what_moves_hides_by_its_outline() {
        let dir = std::env::temp_dir().join(format!("holo-outline-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (black, white) = (dir.join("b.png"), dir.join("w.png"));
        image::GrayImage::from_pixel(16, 16, image::Luma([0])).save(&black).unwrap();
        image::GrayImage::from_pixel(16, 16, image::Luma([255])).save(&white).unwrap();
        let across = 2.0 * reference_preset().outer_radius_mm;
        let layer = |path: &std::path::Path, size: f64| crate::artwork::Layer { path: path.to_string_lossy().into(), y: -41.0 / across, size: size / across, ..crate::artwork::Layer::plain() };
        let picture = |id: &str, layer: crate::artwork::Layer, frames| Item::Picture(SceneImage { id: id.into(), name: id.into(), width: 16, height: 16, colour: false, exposure: None, text: None, visible: true, made: None, frames, layer });
        let frame = model3d::Frame { id: "f".into(), name: "f".into(), width: 16, height: 16, layer: layer(&black, 10.0) };
        let film = picture("film", layer(&black, 10.0), vec![frame]);
        let still = picture("still", layer(&white, 24.0), vec![]);
        let middle = |sc: Scene| run(&sc, 128).flat.at(0.0, -41.0 / across);
        assert_eq!(middle(Scene::of(vec![pos("0", 0.0, 90.0).holding(vec![film.clone(), still.clone()])])), None, "black hides the picture under it");
        assert_eq!(middle(Scene::of(vec![pos("0", 0.0, 90.0).holding(vec![still.clone()]), pos("1", 0.0, 90.0).holding(vec![film])])), Some(0), "but not another position's");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A change solves only what now shows something else, and comes out as a fresh solve does.
    #[test]
    fn a_changed_position_comes_out_as_solved_afresh() {
        let preset = reference_preset();
        let shared = design::shared_codebook(0.1333);
        let opts = Options { grid: 96, ..Default::default() };
        let at = |x: f64| pos("0", 0.0, 90.0).holding(vec![Item::Model(SceneObject { motion: slide(3.0), ..star(x, 41.0) }), Item::Model(SceneObject { motion: slide(5.0), ..star(0.0, -41.0) })]);
        let merged = |p: &Position, before| merge(p, &[], LAMP_MM, &opts, &shared.1, &preset, before, &|_| {}).unwrap().views;
        let first = merged(&at(0.0), None);
        let (again, fresh) = (merged(&at(2.0), Some(&first)), merged(&at(2.0), None));
        assert!(again.cells == fresh.cells && again.weights == fresh.weights);
        let same = again.cells.iter().zip(&again.asked).filter(|(c, a)| first.cells.binary_search(c).is_ok_and(|i| first.asked[i] == **a)).count();
        assert!(same > 100 && same < again.cells.len(), "{same} of {} cells unchanged", again.cells.len());
    }

    #[test]
    fn the_higher_of_a_picture_and_a_model_takes_the_disc_they_share() {
        let dir = std::env::temp_dir().join(format!("holo-order-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("p.png");
        image::GrayImage::from_pixel(16, 16, image::Luma([40])).save(&path).unwrap();
        let preset = reference_preset();
        let across = 2.0 * preset.outer_radius_mm;
        let model = star(0.0, 41.0);
        let picture = SceneImage {
            id: "pic".into(), name: "p".into(), width: 16, height: 16, colour: false, exposure: None, text: None, visible: true, made: None, frames: vec![],
            layer: crate::artwork::Layer { path: path.to_string_lossy().into(), y: -41.0 / across, size: 30.0 / across, ..crate::artwork::Layer::plain() },
        };
        let shared = design::shared_codebook(0.1333);
        let opts = Options { grid: 128, ..Default::default() };
        let owner_at_star = |items: Vec<Item>| {
            let sc = Scene::of(vec![pos("0", 0.0, 30.0).holding(items)]);
            let sol = solve(&sc, &opts, &shared.0, &shared.1, &preset).unwrap();
            sol.flat.at(0.0, -41.0 / across)
        };
        assert_eq!(owner_at_star(vec![Item::Picture(picture.clone()), Item::Model(model.clone())]), Some(0), "picture on top");
        assert_eq!(owner_at_star(vec![Item::Model(model.clone()), Item::Picture(picture.clone())]), None, "model on top");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The light's change of direction at `at` (mm, viewer's frame: right, up) under `lamp_mm`, seen
    /// from the head centre: its size along the track and along the radius. The eye is on the disc's
    /// axis, so its part runs along the radius only: along the track there is only the lamp's.
    fn centre_g(opts: &Options, lamp_mm: V3, at: [f64; 2]) -> (f64, f64) {
        let unit = |v: V3| {
            let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            [v[0] / n, v[1] / n, v[2] / n]
        };
        let len = at[0].hypot(at[1]);
        let r = [at[0] / len, at[1] / len];
        let (l, e) = (unit([lamp_mm[0] - at[0], lamp_mm[1] - at[1], lamp_mm[2]]), unit([-at[0], -at[1], opts.distance_mm]));
        let g = [l[0] + e[0], l[1] + e[1]];
        ((-g[0] * r[1] + g[1] * r[0]).abs(), (g[0] * r[0] + g[1] * r[1]).abs())
    }

    /// How well a colour picture shows at `at` (mm, viewer's frame: right, up) under `lamp_mm`, 0 to
    /// 1: seen from the head centre, as colour pictures are solved, within reach of the codebook,
    /// with little light along the radius. As `colourAt` in `usability.ts`.
    fn colour_suit(opts: &Options, lamp_mm: V3, at: [f64; 2]) -> f64 {
        let smooth = |e0: f64, e1: f64, x: f64| {
            let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let (gt, gr) = centre_g(opts, lamp_mm, at);
        let reach = smooth(0.14, 0.26, gt) * (1.0 - smooth(0.48, 0.60, gt));
        let along = (0.33 / gt.max(0.24)).powf(1.5).min(1.0);
        let radial = gr / 0.46;
        reach * along * (-0.5 * radial * radial).exp()
    }

    /// A position with a lamp and distance of its own is solved as if they were the scene's.
    #[test]
    fn a_position_is_solved_under_its_own_lamp() {
        let preset = reference_preset();
        let books = design::shared_codebook(0.1333);
        let (cb, resp) = (&books.0, &books.1);
        let opts = Options { grid: 64, ..Default::default() };
        let (lamp, distance) = ([-150.0, 0.0, 300.0], 250.0);
        let shown = |p: Position| p.holding(vec![Item::Model(star(0.0, 41.0))]);
        let of = |p: Position| Scene::of(vec![shown(p)]);
        let weights = |sc: &Scene| solve(sc, &opts, cb, resp, &preset).unwrap().solved.weights.clone();
        let shared = weights(&of(pos("0", 0.0, 90.0)));
        let whole = weights(&Scene { lamp_mm: Some(lamp), distance_mm: Some(distance), ..of(pos("0", 0.0, 90.0)) });
        let own = weights(&of(Position { lamp_mm: Some(lamp), distance_mm: Some(distance), ..pos("0", 0.0, 90.0) }));
        assert_eq!(own, whole);
        assert_ne!(own, shared);
    }

    #[test]
    fn spin_look_follows_the_lamp() {
        let opts = Options::default();
        let look = |l: V3| spin_look(l).to_degrees().round();
        // A quarter turn on from the lamp: above, above right, right, left, below.
        for (lamp, want) in [([0.0, 150.0, 400.0], 90.0), ([106.1, 106.1, 400.0], 135.0), ([150.0, 0.0, 400.0], 180.0), ([-150.0, 0.0, 400.0], 0.0), ([0.0, -150.0, 400.0], 270.0)] {
            assert_eq!(look(lamp), want, "{lamp:?}");
            // And colour shows there.
            let a = spin_look(lamp);
            assert!(colour_suit(&opts, lamp, [41.0 * a.sin(), 41.0 * a.cos()]) > 0.8, "{lamp:?}");
        }
        assert_eq!(look([0.0, 0.0, 400.0]), 90.0);
    }

    #[test]
    fn spin_angle_brings_the_point_to_the_look() {
        for (x, y) in [(0.0, -41.0), (30.0, 12.0), (-20.0, 35.0)] {
            for look_deg in [0.0f64, 90.0, 250.0] {
                let at = turn([x, y, 0.0], -spin_angle(x, y, look_deg.to_radians()));
                let seen = at[0].atan2(-at[1]).to_degrees().rem_euclid(360.0);
                assert!((seen - look_deg).abs() < 1e-9 || (seen - look_deg).abs() > 360.0 - 1e-9, "({x}, {y}) at {look_deg}: seen at {seen}");
            }
        }
    }

    #[test]
    fn spinning_colour_picture_is_right_wherever_it_passes_the_look() {
        let dir = std::env::temp_dir().join(format!("holo-spin-pic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rb.png");
        image::RgbImage::from_fn(16, 16, |x, _| if x < 8 { image::Rgb([255, 0, 0]) } else { image::Rgb([0, 0, 255]) }).save(&path).unwrap();
        let preset = reference_preset();
        let across = 2.0 * preset.outer_radius_mm;
        let shared = design::shared_codebook(0.1333);
        let (cb, resp) = (&shared.0, &shared.1);
        let opts = Options { grid: 128, ..Default::default() };
        let (k, plain) = (resp.options, resp.options - 1);
        let top_lamp = [0.0, 150.0, 400.0];
        // The picture sits at 12 o'clock; the position is looked at where colour shows best.
        let picture = SceneImage {
            id: "pic".into(),
            name: "rb".into(),
            width: 16,
            height: 16,
                        colour: true,
            exposure: None,
            text: None, visible: true, made: None,
            frames: vec![],
            layer: crate::artwork::Layer { path: path.to_string_lossy().into(), x: 0.0, y: -41.0 / across, size: 28.0 / across, ..crate::artwork::Layer::plain() },
        };
        let spinning = Position { spin: true, ..pos("0", 0.0, 90.0) };
        let sc = Scene { lamp_mm: Some(top_lamp), ..Scene::of(vec![spinning.holding(vec![Item::Picture(picture)])]) };
        let sol = solve(&sc, &opts, cb, resp, &preset).unwrap();
        let seen = |x: f64, y: f64, hx: f64, angle: f64| -> [f64; 3] {
            let (eye, lamp) = eye_and_lamp(&opts, top_lamp, hx, angle);
            let (gt, gr) = scene::g_at(&scene::Scene { light_mm: lamp, camera_mm: eye, ..Default::default() }, x, y);
            let w = sol.solved.cell(x / across + 0.5, y / across + 0.5).unwrap();
            let pl = resp.at(plain, gt, gr);
            let mut rgb = [0.0f64; 3];
            for j in 0..k {
                let c = resp.at(j, gt, gr);
                for ch in 0..3 {
                    rgb[ch] += w[j] as f64 * c[ch] as f64;
                }
            }
            rgb.map(|v| v * (1.0 - resp.leak)).iter().zip(pl).map(|(v, p)| v + resp.leak * p as f64).collect::<Vec<_>>().try_into().unwrap()
        };
        let look = spin_look(top_lamp);
        for hx in [0.0] {
            let (red, blue) = (seen(-7.0, -41.0, hx, spin_angle(-7.0, -41.0, look)), seen(7.0, -41.0, hx, spin_angle(7.0, -41.0, look)));
            assert!(red[0] > red[1] && red[0] > red[2], "hx={hx}: red half turned to the look should be red: {red:?}");
            assert!(blue[2] > blue[0] && blue[2] > blue[1], "hx={hx}: blue half turned to the look should be blue: {blue:?}");
        }
    }

    #[test]
    fn spinning_colour_picture_shows_under_a_side_lamp() {
        let dir = std::env::temp_dir().join(format!("holo-spin-side-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rb.png");
        image::RgbImage::from_fn(16, 16, |x, _| if x < 8 { image::Rgb([255, 0, 0]) } else { image::Rgb([0, 0, 255]) }).save(&path).unwrap();
        let preset = reference_preset();
        let across = 2.0 * preset.outer_radius_mm;
        let shared = design::shared_codebook(0.1333);
        let (cb, resp) = (&shared.0, &shared.1);
        let opts = Options { grid: 128, ..Default::default() };
        let (k, plain) = (resp.options, resp.options - 1);
        let right = [150.0, 0.0, 400.0];
        let picture = SceneImage {
            id: "pic".into(),
            name: "rb".into(),
            width: 16,
            height: 16,
            colour: true,
            exposure: None,
            text: None, visible: true, made: None,
            frames: vec![],
            layer: crate::artwork::Layer { path: path.to_string_lossy().into(), x: 0.0, y: -41.0 / across, size: 28.0 / across, ..crate::artwork::Layer::plain() },
        };
        let spinning = Position { spin: true, ..pos("0", 0.0, 90.0) };
        let sc = Scene { lamp_mm: Some(right), ..Scene::of(vec![spinning.holding(vec![Item::Picture(picture)])]) };
        let sol = solve(&sc, &opts, cb, resp, &preset).unwrap();
        let look = spin_look(right);
        let seen = |x: f64, y: f64| -> [f64; 3] {
            let (eye, lamp) = eye_and_lamp(&opts, right, 0.0, spin_angle(x, y, look));
            let (gt, gr) = scene::g_at(&scene::Scene { light_mm: lamp, camera_mm: eye, ..Default::default() }, x, y);
            let w = sol.solved.cell(x / across + 0.5, y / across + 0.5).unwrap();
            let pl = resp.at(plain, gt, gr);
            let mut rgb = [0.0f64; 3];
            for j in 0..k {
                let c = resp.at(j, gt, gr);
                for ch in 0..3 {
                    rgb[ch] += w[j] as f64 * c[ch] as f64;
                }
            }
            std::array::from_fn(|ch| (1.0 - resp.leak) * rgb[ch] + resp.leak * pl[ch] as f64)
        };
        let (red, blue) = (seen(-7.0, -41.0), seen(7.0, -41.0));
        assert!(red[0] > 2.0 * red[1] && red[0] > 2.0 * red[2], "red half at the look should be red: {red:?}");
        assert!(blue[2] > 2.0 * blue[0] && blue[2] > 2.0 * blue[1], "blue half at the look should be blue: {blue:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn oklab_jacobian_matches_finite_differences() {
        let eps = 1e-6;
        for rgb in [[0.5, 0.5, 0.5], [0.8, 0.2, 0.1], [0.05, 0.4, 0.9]] {
            let jac = oklab_jacobian(rgb);
            for col in 0..3 {
                let mut hi = rgb;
                let mut lo = rgb;
                hi[col] += eps;
                lo[col] -= eps;
                let d_lab = [
                    (linear_srgb_to_oklab(hi)[0] - linear_srgb_to_oklab(lo)[0]) / (2.0 * eps),
                    (linear_srgb_to_oklab(hi)[1] - linear_srgb_to_oklab(lo)[1]) / (2.0 * eps),
                    (linear_srgb_to_oklab(hi)[2] - linear_srgb_to_oklab(lo)[2]) / (2.0 * eps),
                ];
                for row in 0..3 {
                    assert!(
                        (jac[row][col] - d_lab[row]).abs() < 1e-5,
                        "rgb={rgb:?} ({row},{col}): jac={} fd={}",
                        jac[row][col],
                        d_lab[row]
                    );
                }
            }
        }
    }

    #[test]
    fn robust_colour_cell_keeps_black_dark_across_poses() {
        let shared = design::shared_codebook(0.1333);
        let resp = &shared.1;
        let opts = Options::default();
        let (k, plain) = (resp.options, resp.options - 1);
        let poses = colour_poses(&opts, LAMP_MM, 0.0);
        let (x, y) = (0.0, -41.0);

        let w = solve_colour_cell(x, y, [0.0, 0.0, 0.0], 1.0, &poses, resp);

        let eval_pose = |w: &[f32], (eye, lamp): (V3, V3)| -> (f64, f64) {
            let (gt, gr) = scene::g_at(&scene::Scene { light_mm: lamp, camera_mm: eye, ..Default::default() }, x, y);
            let pl = resp.at(plain, gt, gr);
            let mut rgb = [0.0f64; 3];
            for j in 0..k {
                let c = resp.at(j, gt, gr);
                for ch in 0..3 {
                    rgb[ch] += w[j] as f64 * c[ch] as f64;
                }
            }
            for ch in 0..3 {
                rgb[ch] = (1.0 - resp.leak) * rgb[ch] + resp.leak * pl[ch] as f64;
            }
            let luma = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
            let lab = linear_srgb_to_oklab(rgb);
            let de = (lab[0] * lab[0] + lab[1] * lab[1] + lab[2] * lab[2]).sqrt();
            (luma, de)
        };

        let mut max_y = 0.0f64;
        let mut mean_de = 0.0f64;
        for &(pose, _) in &poses {
            let (y_val, de) = eval_pose(&w, pose);
            max_y = max_y.max(y_val);
            mean_de += de / poses.len() as f64;
        }
        assert!(max_y < 0.09, "robust black should stay dark across poses: max_y={max_y:.4}");
        assert!(mean_de < 0.45, "robust black should have low Oklab error across poses: mean_de={mean_de:.4}");
    }

    #[test]
    fn robust_colour_cell_keeps_mid_grey_sweep_error_low() {
        let shared = design::shared_codebook(0.1333);
        let resp = &shared.1;
        let opts = Options::default();
        let (k, plain) = (resp.options, resp.options - 1);
        let poses = colour_poses(&opts, LAMP_MM, 0.0);
        let (x, y) = (0.0, -41.0);
        let grey = [128.0f32, 128.0, 128.0];
        let target_lab = linear_srgb_to_oklab([srgb_to_linear(128.0); 3]);

        let w = solve_colour_cell(x, y, grey, 1.0, &poses, resp);

        let sweep: Vec<(V3, V3)> = [-2.0f64, -1.5, -1.0, -0.5, 0.0, 0.5, 1.0, 1.5, 2.0]
            .into_iter()
            .map(|deg| tilted_eye_and_lamp(&opts, LAMP_MM, deg.to_radians(), 0.0))
            .collect();

        let de: f64 = sweep
            .iter()
            .map(|&(eye, lamp)| {
                let (gt, gr) = scene::g_at(&scene::Scene { light_mm: lamp, camera_mm: eye, ..Default::default() }, x, y);
                let pl = resp.at(plain, gt, gr);
                let mut rgb = [0.0f64; 3];
                for j in 0..k {
                    let c = resp.at(j, gt, gr);
                    for ch in 0..3 {
                        rgb[ch] += w[j] as f64 * c[ch] as f64;
                    }
                }
                for ch in 0..3 {
                    rgb[ch] = (1.0 - resp.leak) * rgb[ch] + resp.leak * pl[ch] as f64;
                }
                let lab = linear_srgb_to_oklab(rgb);
                ((lab[0] - target_lab[0]).powi(2) + (lab[1] - target_lab[1]).powi(2) + (lab[2] - target_lab[2]).powi(2)).sqrt()
            })
            .sum::<f64>()
            / sweep.len() as f64;

        assert!(de < 0.15, "mid-grey sweep Oklab dE should stay low: de={de:.4}");
    }

    #[test]
    fn robust_colour_cell_holds_edge_of_reach_hue_without_washout() {
        let shared = design::shared_codebook(0.1333);
        let resp = &shared.1;
        let opts = Options::default();
        let (k, plain) = (resp.options, resp.options - 1);
        let poses = colour_poses(&opts, [150.0, 0.0, 400.0], 0.0);
        let pose = poses[0].0;
        let a = 140f64.to_radians();
        let (x, y) = (41.0 * a.sin(), -41.0 * a.cos());
        let green = [0.0, 255.0, 85.0];
        let asked = srgb_to_linear(255.0) * 0.7152 + srgb_to_linear(85.0) * 0.0722;

        let w = solve_colour_cell(x, y, green, 1.0, &poses, resp);
        let (gt, gr) = scene::g_at(&scene::Scene { light_mm: pose.1, camera_mm: pose.0, ..Default::default() }, x, y);
        let luma = |c: [f32; 3]| 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64;
        let seen = (1.0 - resp.leak) * (0..k).map(|j| w[j] as f64 * luma(resp.at(j, gt, gr))).sum::<f64>() + resp.leak * luma(resp.at(plain, gt, gr));
        assert!(seen < 1.25 * asked, "robust Oklab solver washed out edge-of-reach green: seen={seen:.3} vs asked={asked:.3}");
    }

    #[test]
    fn colour_picture_solves_weights_into_matching_hues_without_flat_owner() {
        let dir = std::env::temp_dir().join(format!("holo-colour-pic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rb.png");
        let img = image::RgbImage::from_fn(16, 16, |x, _| {
            if x < 8 { image::Rgb([255, 0, 0]) } else { image::Rgb([0, 0, 255]) }
        });
        img.save(&path).unwrap();
        let preset = reference_preset();
        let across = 2.0 * preset.outer_radius_mm;
        let make_pic = |colour: bool| SceneImage {
            id: "pic".into(),
            name: "rb".into(),
            width: 16,
            height: 16,
                        colour,
            exposure: None,
            text: None, visible: true, made: None,
            frames: vec![],
            layer: crate::artwork::Layer {
                path: path.to_string_lossy().into(),
                x: 41.0 / across,
                y: 0.0,
                size: 28.0 / across,
                ..crate::artwork::Layer::plain()
            },
        };
        let shared = design::shared_codebook(0.1333);
        let (cb, resp) = (&shared.0, &shared.1);
        let opts = Options { grid: 128, ..Default::default() };
        let k = resp.options;
        let plain = k - 1;
        let eval_pt = |sol: &Solution, lamp_mm: [f64; 3], hx: f64, x: f64, y: f64| -> [f64; 3] {
            let (eye, lamp) = eye_and_lamp(&opts, lamp_mm, hx, 0.0);
            let sc_view = scene::Scene { light_mm: lamp, camera_mm: eye, ..Default::default() };
            let w = sol.solved.cell(x / across + 0.5, y / across + 0.5).unwrap();
            let (gt, gr) = scene::g_at(&sc_view, x, y);
            let pl = resp.at(plain, gt, gr);
            let mut rgb = [0.0f64; 3];
            for j in 0..k {
                let c = resp.at(j, gt, gr);
                for ch in 0..3 {
                    rgb[ch] += w[j] as f64 * c[ch] as f64;
                }
            }
            for ch in 0..3 {
                rgb[ch] = (1.0 - resp.leak) * rgb[ch] + resp.leak * pl[ch] as f64;
            }
            rgb
        };

        // (a) Colour picture at 3 o'clock under Top light: no flat owner cells; seen from the head
        // centre, red-dominant on the red half and blue-dominant on the blue half.
        let top_lamp = [0.0, 150.0, 400.0];
        let sc_colour = Scene { lamp_mm: Some(top_lamp), ..Scene::of(vec![pos("0", 0.0, 90.0).holding(vec![Item::Picture(make_pic(true))])]) };
        let sol_colour = solve(&sc_colour, &opts, cb, resp, &preset).unwrap();
        assert!(sol_colour.flat.owner.iter().all(|&o| o == 0), "colour picture must not claim flat_owner");
        for hx in [0.0] {
            let red = eval_pt(&sol_colour, top_lamp, hx, 34.0, 0.0);
            let blue = eval_pt(&sol_colour, top_lamp, hx, 48.0, 0.0);
            assert!(red[0] > red[1] && red[0] > red[2], "hx={hx}: red half should be red-dominant: {red:?}");
            assert!(blue[2] > blue[0] && blue[2] > blue[1], "hx={hx}: blue half should be blue-dominant: {blue:?}");
        }

        // (b) 4-quadrant RGBW picture at 3 o'clock under Top-right light at lower exposure (0.6):
        // exposure = 0.6 keeps red on SA[0] (0.420 /um) instead of pulling in [0x83] (0.469 /um).
        let rgbw_path = dir.join("rgbw.png");
        let rgbw = image::RgbImage::from_fn(16, 16, |x, y| match (x < 8, y < 8) {
            (true, true) => image::Rgb([255, 0, 0]),
            (false, true) => image::Rgb([0, 220, 0]),
            (true, false) => image::Rgb([0, 0, 255]),
            (false, false) => image::Rgb([240, 240, 240]),
        });
        rgbw.save(&rgbw_path).unwrap();
        let make_rgbw = |exposure: Option<f64>| SceneImage {
            id: "rgbw".into(),
            name: "rgbw".into(),
            width: 16,
            height: 16,
                        colour: true,
            exposure,
            text: None, visible: true, made: None,
            frames: vec![],
            layer: crate::artwork::Layer {
                path: rgbw_path.to_string_lossy().into(),
                x: 41.0 / across,
                y: 0.0,
                size: 28.0 / across,
                ..crate::artwork::Layer::plain()
            },
        };
        let top_right = [150.0, 150.0, 400.0];
        let sc_rgbw = Scene { lamp_mm: Some(top_right), ..Scene::of(vec![pos("0", 0.0, 90.0).holding(vec![Item::Picture(make_rgbw(Some(0.6)))])]) };
        let sol_rgbw = solve(&sc_rgbw, &opts, cb, resp, &preset).unwrap();
        for hx in [0.0] {
            let r = eval_pt(&sol_rgbw, top_right, hx, 34.0, -7.0);
            let g = eval_pt(&sol_rgbw, top_right, hx, 48.0, -7.0);
            let b = eval_pt(&sol_rgbw, top_right, hx, 34.0, 7.0);
            let w = eval_pt(&sol_rgbw, top_right, hx, 48.0, 7.0);
            assert!(r[0] > r[1] && r[0] > r[2], "hx={hx}: red quadrant not red-dominant: {r:?}");
            assert!(g[1] > g[0] && g[1] > g[2], "hx={hx}: green quadrant not green-dominant: {g:?}");
            assert!(b[2] > b[0] && b[2] > b[1], "hx={hx}: blue quadrant not blue-dominant: {b:?}");
            let mean = (w[0] + w[1] + w[2]) / 3.0;
            let spread = (w[0].max(w[1]).max(w[2]) - w[0].min(w[1]).min(w[2])) / mean.max(1e-9);
            assert!(spread < 0.25, "hx={hx}: white quadrant not neutral (spread={spread:.3}): {w:?}");
        }

        // (c) 4-quadrant RGBW picture at 3 o'clock under Top light at default exposure (1.0), plus
        // per-picture exposure brightness scaling (1.3 brighter than 0.5).
        let solve_top_rgbw = |exposure: Option<f64>| {
            let sc = Scene { lamp_mm: Some(top_lamp), ..Scene::of(vec![pos("0", 0.0, 90.0).holding(vec![Item::Picture(make_rgbw(exposure))])]) };
            solve(&sc, &opts, cb, resp, &preset).unwrap()
        };
        let sol_default = solve_top_rgbw(None);
        let sol_dim = solve_top_rgbw(Some(0.5));
        let sol_bright = solve_top_rgbw(Some(1.3));
        for hx in [0.0] {
            let r = eval_pt(&sol_default, top_lamp, hx, 34.0, -7.0);
            let g = eval_pt(&sol_default, top_lamp, hx, 48.0, -7.0);
            let b = eval_pt(&sol_default, top_lamp, hx, 34.0, 7.0);
            let w = eval_pt(&sol_default, top_lamp, hx, 48.0, 7.0);
            assert!(r[0] > r[1] && r[0] > r[2], "default exp hx={hx}: red not red-dominant: {r:?}");
            assert!(g[1] > g[0] && g[1] > g[2], "default exp hx={hx}: green not green-dominant: {g:?}");
            assert!(b[2] > b[0] && b[2] > b[1], "default exp hx={hx}: blue not blue-dominant: {b:?}");
            let mean = (w[0] + w[1] + w[2]) / 3.0;
            let spread = (w[0].max(w[1]).max(w[2]) - w[0].min(w[1]).min(w[2])) / mean.max(1e-9);
            assert!(spread < 0.25, "default exp hx={hx}: white not neutral (spread={spread:.3}): {w:?}");
        }
        let luma3 = |c: [f64; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let y_dim = luma3(eval_pt(&sol_dim, top_lamp, 0.0, 48.0, -7.0));
        let y_bright = luma3(eval_pt(&sol_bright, top_lamp, 0.0, 48.0, -7.0));
        assert!(y_bright > y_dim * 1.3, "exposure=1.3 ({y_bright:.3}) should be brighter than 0.5 ({y_dim:.3})");

        // (d) Mono picture: flat owner set, weights untouched (background everywhere).
        let sc_mono = Scene::of(vec![pos("0", 0.0, 90.0).holding(vec![Item::Picture(make_pic(false))])]);
        let sol_mono = solve(&sc_mono, &opts, cb, resp, &preset).unwrap();
        assert_eq!(sol_mono.flat.at(34.0 / across, 0.0), Some(0));
        assert_eq!(sol_mono.flat.at(48.0 / across, 0.0), Some(0));
        let bg = design::background_entry(cb).unwrap();
        for cell in sol_mono.solved.weights.chunks_exact(k) {
            for (j, &w) in cell.iter().enumerate() {
                let want = if j == bg { 1.0 } else { 0.0 };
                assert_eq!(w, want, "mono picture must leave weights as background");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn run(scene: &Scene, grid: usize) -> Solution {
        let shared = design::shared_codebook(0.1333);
        solve(scene, &Options { grid, ..Default::default() }, &shared.0, &shared.1, &reference_preset()).unwrap()
    }

    fn look(scene: &Scene, angle: f64, head: f64) -> Vec<[f32; 3]> {
        let shared = design::shared_codebook(0.1333);
        let (e, l) = eye_and_lamp(&Options::default(), LAMP_MM, head, angle);
        super::super::lightfield::render_float(&run(scene, 128).solved, &shared.1, &reference_preset(), e, l, 128, false)
    }

    /// Mean luminance, and its centre along x, of a box round the top of the disc as the viewer
    /// has it: the disc is turned so that `angle` is at the top.
    fn at_top(px: &[[f32; 3]], angle: f64) -> (f64, f64, f64) {
        let ro = reference_preset().outer_radius_mm;
        let (mut s, mut sx, mut w, mut n) = (0.0, 0.0, 0.0, 0.0);
        for iy in 0..64 {
            for ix in 0..64 {
                let (x, y) = (-14.0 + 28.0 * ix as f64 / 63.0, -54.0 + 26.0 * iy as f64 / 63.0);
                let q = turn([x, y, 0.0], angle);
                let (u, v) = (((q[0] / (2.0 * ro) + 0.5) * 128.0) as usize, ((q[1] / (2.0 * ro) + 0.5) * 128.0) as usize);
                let p = px[v.min(127) * 128 + u.min(127)];
                let l = 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
                s += l;
                n += 1.0;
                let lit = (l - 0.12).max(0.0);
                sx += lit * x;
                w += lit;
            }
        }
        (s / n, sx / w.max(1e-9), w)
    }

    #[test]
    fn a_position_looks_the_same_whatever_its_angle_once_turned_to() {
        let top = at_top(&look(&scene(&[0.0], vec![star(0.0, 41.0)]), 0.0, 0.0), 0.0);
        assert!(top.2 > 1.0, "lit at the top: {top:?}");
        for deg in [90.0f64, 137.0, 180.0, 300.0] {
            let m = at_top(&look(&scene(&[deg], vec![star(0.0, 41.0)]), deg.to_radians(), 0.0), deg.to_radians());
            assert!((m.0 / top.0 - 1.0).abs() < 0.08, "{deg}: {m:?} against {top:?}");
            assert!((m.1 - top.1).abs() < 0.8, "{deg}: {m:?} against {top:?}");
        }
    }

    #[test]
    fn tilting_moves_the_eye_across_the_disc_and_keeps_the_lamp_to_the_right_of_it() {
        let o = Options::default();
        let (e, l) = tilted_eye_and_lamp(&o, LAMP_MM, 0.0, 0.0);
        assert_eq!((e, l), eye_and_lamp(&o, LAMP_MM, 0.0, 0.0));
        let (e, l) = tilted_eye_and_lamp(&o, LAMP_MM, 4f64.to_radians(), 0.0);
        assert!(e[0] < -20.0 && l[0] < LAMP_MM[0] && l[0] > e[0], "{e:?} {l:?}");
    }

    #[test]
    fn every_position_shows_its_own_objects_when_turned_to() {
        let s = spread(&[0.0, 120.0, 240.0], ["0", "1", "2"].map(|p| (p, star(0.0, 41.0))).to_vec());
        let seen = [0.0f64, 120.0, 240.0].map(|d| at_top(&look(&s, d.to_radians(), 0.0), d.to_radians()).0);
        assert!(seen.iter().all(|v| (v / seen[0] - 1.0).abs() < 0.08), "{seen:?}");
        // Turned to somewhere between two, the top of the disc is dark.
        let between = at_top(&look(&s, 60f64.to_radians(), 0.0), 60f64.to_radians()).0;
        assert!(between < 0.35 * seen[0], "{between} against {seen:?}");
    }

    #[test]
    fn a_turned_position_is_upright_and_not_mirrored() {
        let v = |pos| Vertex { pos, normal: [0.0, 0.0, 1.0], albedo: 1.0, uv: [0.0; 2], material: model3d::NO_MATERIAL };
        let m = Mesh::plain(vec![[v([0.0, 1.0, 0.0]), v([1.0, 0.0, 0.0]), v([-1.0, -1.0, 0.0])]]);
        for deg in [0.0f64, 90.0, 200.0] {
            let a = deg.to_radians();
            let p = place(&m, &star(0.0, 41.0), a, 0.0).unwrap();
            let (up, right) = (turn(p.tris[0][0].pos, -a), turn(p.tris[0][1].pos, -a));
            // The picture's y runs down: up is more negative.
            assert!(up[1] < -50.0 && up[0].abs() < 1e-6, "{deg}: {up:?}");
            assert!(right[0] > 5.0 && (right[1] + 41.0).abs() < 1e-6, "{deg}: {right:?}");
        }
    }

    #[test]
    fn depth_is_eased_round_where_the_object_is_put() {
        let o = SceneObject { position_mm: [0.0, 41.0, -2.0], scale_mm: [30.0; 3], ..star(0.0, 41.0) };
        let mesh = model3d::load_mesh_or_builtin(&o.path).unwrap();
        let z = |t: f64| -> Vec<f64> { place(&mesh, &o, 0.0, t).unwrap().tris.iter().flatten().map(|v| v.pos[2]).collect() };
        let (whole, eased) = (z(0.0), z(3.0));
        assert!(whole.iter().any(|v| (v + 2.0).abs() > 8.0), "deep to begin with");
        assert!(eased.iter().all(|v| (v + 2.0).abs() <= 3.0));
        // What was in front still is.
        for (a, b) in whole.iter().zip(&eased) { for (c, d) in whole.iter().zip(&eased) { assert!(a <= c || b >= d); } }
    }

    #[test]
    fn position_crop_keeps_only_sectors_and_90_is_uncropped() {
        let shared = design::shared_codebook(0.1333);
        let preset = reference_preset();
        let bg = design::background_entry(&shared.0).unwrap();
        let grid = 96usize;
        let opts = Options { grid, ..Default::default() };
        let k = shared.1.options;
        let is = |bg: usize, cell: &[f32]| cell.iter().enumerate().all(|(i, &w)| if i == bg { w == 1.0 } else { w == 0.0 });

        for phi_deg in [0.0f64, 55.0] {
            // Centred near 33 deg off 12 o'clock so part lies inside ±30° and part outside.
            let obj = SceneObject { scale_mm: [28.0; 3], ..star(22.0, 34.0) };
            let make = |crop_deg: f64| Scene::of(vec![pos("0", phi_deg, crop_deg).holding(vec![Item::Model(obj.clone())])]);
            let sol30 = solve(&make(30.0), &opts, &shared.0, &shared.1, &preset).unwrap();
            let sol90 = solve(&make(90.0), &opts, &shared.0, &shared.1, &preset).unwrap();

            // 90° equals everything solved, over what is darkest there.
            let whole = make(90.0).positions.remove(0);
            let raw = merge(&whole, &[], LAMP_MM, &opts, &shared.1, &preset, None, &|_| {}).unwrap().views;
            let dark = |deg: f64| {
                let p = pos("0", phi_deg, deg);
                let crop = flat::PositionCrop::load(&p, preset.outer_radius_mm, None).unwrap();
                darkest_background(&crop, &poses_across(&opts, LAMP_MM, DEFAULT_TILT_DEG, phi_deg.to_radians()), &shared.1, &preset).0
            };
            let mut uncropped = vec![0.0f32; grid * grid * k];
            for cell in uncropped.chunks_exact_mut(k) {
                cell[dark(90.0)] = 1.0;
            }
            for (j, &c) in raw.cells.iter().enumerate() {
                let c = c as usize;
                uncropped[c * k..(c + 1) * k].copy_from_slice(&raw.weights[j * k..(j + 1) * k]);
            }
            assert_eq!(sol90.solved.weights, uncropped, "phi={phi_deg}: crop 90 must equal uncropped");

            let (dark30, dark90) = (dark(30.0), dark(90.0));
            let phi_rad = phi_deg.to_radians();
            let crop_rad = 30.0f64.to_radians();
            let (mut inside_lit, mut outside_lit_in_90) = (0usize, 0usize);
            for c in 0..grid * grid {
                let x = (((c % grid) as f64 + 0.5) / grid as f64 - 0.5) * 2.0 * preset.outer_radius_mm;
                let y = (((c / grid) as f64 + 0.5) / grid as f64 - 0.5) * 2.0 * preset.outer_radius_mm;
                let at = model3d::scene_to_disc(turn([x, y, 0.0], -phi_rad));
                let outside = at[0].abs().atan2(at[1].abs()) > crop_rad;
                let cell30 = &sol30.solved.weights[c * k..(c + 1) * k];
                let cell90 = &sol90.solved.weights[c * k..(c + 1) * k];
                if outside {
                    assert!(is(bg, cell30), "phi={phi_deg}: outside cell {c} must stay background");
                    if !is(dark90, cell90) {
                        outside_lit_in_90 += 1;
                    }
                } else if !is(dark30, cell30) {
                    inside_lit += 1;
                }
            }
            assert!(inside_lit > 0, "phi={phi_deg}: crop 30 should keep cells inside ±30°");
            assert!(outside_lit_in_90 > 0, "phi={phi_deg}: object should extend past ±30° when uncropped");
        }
    }

    #[test]
    fn a_still_model_shows_the_same_in_every_view_from_any_distance() {
        let preset = reference_preset();
        let opts = Options { grid: 96, ..Default::default() };
        let views = |motion: model3d::Motion, distance_mm: f64| drawn(&pos("0", 0.0, 30.0).holding(vec![Item::Model(SceneObject { motion, ..star(0.0, 41.0) })]), &Options { distance_mm, ..opts.clone() }, &preset);
        let still = views(Default::default(), 350.0);
        assert!(still.iter().all(|v| *v == still[0]));
        assert_eq!(views(Default::default(), 180.0), still);
        let moved = views(slide(10.0), 350.0);
        assert_ne!(moved[0], moved[VIEWS - 1]);
    }

    #[test]
    fn a_spinning_star_separates_start_and_end_frames() {
        let shared = design::shared_codebook(0.1333);
        let (cb, resp) = (&shared.0, &shared.1);
        let preset = reference_preset();
        let grid = 192usize;
        let samples: Vec<[f64; 16]> = (0..=64)
            .map(|i| {
                // A half turn looks much the same at both ends, so the star also slides across.
                let t = i as f64 / 64.0;
                let (s, c) = (t * 180.0).to_radians().sin_cos();
                let x = 16.0 * (2.0 * t - 1.0);
                [c, 0.0, s, x, 0.0, 1.0, 0.0, 0.0, -s, 0.0, c, 0.0, 0.0, 0.0, 0.0, 1.0]
            })
            .collect();
        let obj = SceneObject {
            id: "star".into(),
            path: model3d::BUILTIN_SAMPLE_PATH.into(),
            name: "star".into(),
            visible: true,
            position_mm: [0.0, 41.0, 0.0],
            rotation_deg: [0.0; 3],
            scale_mm: [30.0; 3],
                        style: ink::Style::default(),
            motion: model3d::Motion { preset: "spinY".into(), matrix: vec![], samples, vars: vec![] },
        };
        let p0 = pos("0", 0.0, 30.0);
        let lamp = [225.0, 0.0, 400.0];
        let sc = Scene { lamp_mm: Some(lamp), ..Scene::of(vec![p0.clone().holding(vec![Item::Model(obj.clone())])]) };
        let opts = Options { grid, ..Default::default() };
        let sol = solve(&sc, &opts, cb, resp, &preset).unwrap();
        let tilt = DEFAULT_TILT_DEG;

        let targets: Vec<Vec<f32>> = drawn(&sc.positions[0], &opts, &preset).iter().map(|v| v.iter().map(|c| c[0]).collect()).collect();
        let region: Vec<usize> = (0..grid * grid).filter(|&c| targets.iter().any(|t| t[c] > LIT)).collect();
        let pearson = |a: &[f64], b: &[f32]| -> f64 {
            let n = region.len() as f64;
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for &c in &region {
                let (x, y) = (a[c], b[c] as f64);
                sa += x; sb += y; saa += x * x; sbb += y * y; sab += x * y;
            }
            let d = ((saa - sa * sa / n).max(0.0) * (sbb - sb * sb / n).max(0.0)).sqrt();
            if d < 1e-12 { 0.0 } else { (sab - sa * sb / n) / d }
        };
        let render_at = |t: f64| -> Vec<f64> {
            let (e, l) = pose_at(&opts, lamp, tilt, t, 0.0);
            super::super::lightfield::render_float(&sol.solved, resp, &preset, e, l, grid, true)
                .into_iter()
                .map(super::super::lightfield::luma)
                .collect()
        };
        let r0 = render_at(0.0);
        let r_mid = render_at(0.5);
        let r1 = render_at(1.0);
        let mid_v = VIEWS / 2;
        let (c00, c01, c0m) = (pearson(&r0, &targets[0]), pearson(&r0, &targets[VIEWS - 1]), pearson(&r0, &targets[mid_v]));
        let (c11, c10, c1m) = (pearson(&r1, &targets[VIEWS - 1]), pearson(&r1, &targets[0]), pearson(&r1, &targets[mid_v]));
        let (cmm, cm0, cm1) = (pearson(&r_mid, &targets[mid_v]), pearson(&r_mid, &targets[0]), pearson(&r_mid, &targets[VIEWS - 1]));

        // Unlit cell inside the kept sector uses the darkest transform background.
        let bg_default = design::background_entry(cb).unwrap();
        let poses = poses_across(&opts, lamp, tilt, 0.0);
        let crop0 = flat::PositionCrop::load(&p0, preset.outer_radius_mm, None).unwrap();
        let (t_bg, t_bg_max) = darkest_background(&crop0, &poses, resp, &preset);
        let mut default_max = 0.0f64;
        let ro = preset.outer_radius_mm;
        for &(eye, lamp) in &poses {
            let s = scene::Scene { light_mm: lamp, camera_mm: eye, ..Default::default() };
            let (gt, gr) = scene::g_at(&s, 0.0, -41.0);
            let y = (1.0 - resp.leak) * super::super::lightfield::luma(resp.at(bg_default, gt, gr))
                + resp.leak * super::super::lightfield::luma(resp.at(resp.options - 1, gt, gr));
            default_max = default_max.max(y);
        }
        println!(
            "transform_star: t=0(own={c00:.3}, t1={c01:.3}, mid={c0m:.3}) t=0.5(own={cmm:.3}, t0={cm0:.3}, t1={cm1:.3}) t=1(own={c11:.3}, t0={c10:.3}, mid={c1m:.3}) | bg_opt={t_bg} (plain={}) max_y={t_bg_max:.4} vs default_bg(opt {bg_default}) max_y={default_max:.4}",
            t_bg == cb.entries.len(),
        );
        assert!(c00 > c01, "t=0 render must correlate better with t=0 target than t=1: own={c00:.3} other={c01:.3}");
        assert!(c11 > c10, "t=1 render must correlate better with t=1 target than t=0: own={c11:.3} other={c10:.3}");
        assert!(c00 > c0m + 0.15, "t=0 (face-on) must clearly beat t=0.5 (edge-on): own={c00:.3} mid={c0m:.3}");
        assert!(cmm > cm0.max(cm1) + 0.15, "t=0.5 (edge-on) must clearly beat face-on endpoints: own={cmm:.3} t0={cm0:.3} t1={cm1:.3}");
        assert!(c11 > c1m + 0.15, "t=1 (face-on) must clearly beat t=0.5 (edge-on): own={c11:.3} mid={c1m:.3}");
        assert!(t_bg_max <= default_max + 1e-6, "transform background opt {t_bg} ({t_bg_max:.3}) must be at least as dark as default bg ({default_max:.3})");
        // Check an unlit cell at 6 o'clock (0, +41 mm), inside +-30 deg crop sector.
        let unlit_u = 0.5;
        let unlit_v = 0.5 + 41.0 / (2.0 * ro);
        let w = sol.solved.cell(unlit_u, unlit_v).unwrap();
        assert_eq!(w[t_bg], 1.0, "unlit cell inside transform crop sector must use opt {t_bg}");
        // Check an unlit cell at 3 o'clock (+41, 0 mm), outside +-30 deg crop sector, keeps default background.
        let out_w = sol.solved.cell(0.5 + 41.0 / (2.0 * ro), 0.5).unwrap();
        assert_eq!(out_w[bg_default], 1.0, "unlit cell outside transform crop sector must keep default background");
    }

    #[test]
    fn a_scene_without_motion_reads_with_defaults() {
        let json = r#"{
            "version": 4,
            "positions": [{"id": "p0", "name": "", "phiDeg": 15.0, "items": [{
                "kind": "model",
                "id": "o0",
                "path": "a.obj",
                "name": "a",
                "positionMm": [0, 41, 6],
                "rotationDeg": [0, 0, 0],
                "scaleMm": 22
            }]}]
        }"#;
        let s: Scene = serde_json::from_str(json).unwrap();
        assert_eq!(s.positions.len(), 1);
        let o = s.models().next().unwrap();
        assert_eq!(o.scale_mm, [22.0; 3], "one size is the same on all three axes");
        assert!(s.positions[0].crops.is_empty(), "a position without crops keeps the whole ring");
        assert_eq!(o.motion.sample(0.5), model3d::IDENTITY_MAT4);
        assert!(o.motion.samples.is_empty());
    }

    #[test]
    fn a_solve_tells_how_far_it_is() {
        let shared = design::shared_codebook(0.1333);
        let opts = Options { grid: 128, ..Default::default() };
        let told = Mutex::new(vec![]);
        solve_telling(&spread(&[0.0, 90.0], vec![("0", star(0.0, 40.5)), ("1", star(0.0, 40.5))]), &opts, &shared.0, &shared.1, &reference_preset(), &|f| told.lock().unwrap().push(f)).unwrap();
        let told = told.into_inner().unwrap();
        let near = |share: f64| told.iter().any(|f| (f - share).abs() < 0.02);
        assert!(told.iter().all(|f| (0.0..=1.0 + 1e-9).contains(f)));
        assert!([0.1, 0.3, 0.5, 0.8, 1.0].into_iter().all(near), "{told:?}");
    }

    /// Where the time goes, for a scene of three positions.
    #[test]
    #[ignore]
    fn time_solve() {
        let path = std::env::var("MODEL").unwrap();
        let _ = model3d::load_mesh_or_builtin(&path).unwrap();
        let shared = design::shared_codebook(0.1333);
        let girl = |size: f64| SceneObject { path: path.clone(), scale_mm: [size; 3], position_mm: [0.0, 41.0, 0.0], ..star(0.0, 41.0) };
        for grid in [128usize, 192, 256, 384, 512] {
            for n in [1usize, 3] {
                let s = spread(&[0.0, 90.0, 225.0][..n], ["0", "1", "2"][..n].iter().map(|&p| (p, girl(32.0 + grid as f64 * 1e-4))).collect());
                let t = std::time::Instant::now();
                let sol = run(&s, grid);
                let solved = t.elapsed();
                let t = std::time::Instant::now();
                let (e, l) = eye_and_lamp(&Options::default(), LAMP_MM, 0.0, 0.0);
                design::render(&sol.solved, &shared.1, &reference_preset(), &ViewSpec::lamp("", e, l), 576, 1.0);
                let most: usize = sol.solved.weights.chunks_exact(sol.solved.options).map(|w| w.iter().filter(|&&v| v > 1e-3).count()).max().unwrap();
                println!("grid {grid} positions {n}: solve {solved:?} render {:?} most weights in a cell {most}", t.elapsed());
            }
        }
    }

    /// Writes what the graphics card is given and what `design::render` makes of the same scene.
    #[test]
    #[ignore]
    fn dump_for_the_graphics_card() {
        let out = std::env::var("HOLO_OUT").unwrap();
        let shared = design::shared_codebook(0.1333);
        let preset = reference_preset();
        let s = run(&spread(&[0.0, 120.0], vec![("0", star(0.0, 41.0)), ("1", star(0.0, 41.0))]), 256);
        std::fs::write(format!("{out}/weights.bin"), weight_layers(&s.solved, &[])).unwrap();
        std::fs::write(format!("{out}/tables.bin"), response_tables(&shared.1, &[], preset.base_pitch_um)).unwrap();
        for (i, (tilt, angle)) in [(0.0f64, 0.0f64), (3.0, 0.0), (-3.0, 120.0)].into_iter().enumerate() {
            let (e, l) = tilted_eye_and_lamp(&Options::default(), LAMP_MM, tilt.to_radians(), angle.to_radians());
            let px = design::render(&s.solved, &shared.1, &preset, &ViewSpec::lamp("", e, l), 512, 1.0);
            std::fs::write(format!("{out}/ref{i}.bin"), px).unwrap();
        }
    }

    /// One model as the app would have it, for the graphics card and for `render_float`, to compare.
    #[test]
    #[ignore]
    fn dump_model_for_the_graphics_card() {
        let shared = design::shared_codebook(0.1333);
        let preset = reference_preset();
        let out = std::env::var("HOLO_OUT").unwrap();
        let o = SceneObject { path: std::env::var("MODEL").unwrap(), scale_mm: [45.0; 3], position_mm: [0.0, 41.0, 0.0], ..star(0.0, 41.0) };
        let opts = Options::default();
        let sol = solve(&scene(&[0.0], vec![o]), &opts, &shared.0, &shared.1, &preset).unwrap();
        std::fs::write(format!("{out}/weights.bin"), weight_layers(&sol.solved, &[])).unwrap();
        std::fs::write(format!("{out}/tables.bin"), response_tables(&shared.1, &[], preset.base_pitch_um)).unwrap();
        let (e, l) = eye_and_lamp(&opts, LAMP_MM, 0.0, 0.0);
        let n = 512;
        let px = super::super::lightfield::render_float(&sol.solved, &shared.1, &preset, e, l, n, true);
        let enc = |v: f32| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
        let img = image::RgbImage::from_fn(n as u32, n as u32, |x, y| image::Rgb(px[y as usize * n + x as usize].map(enc)));
        img.save(format!("{out}/cpu-1x.png")).unwrap();
        let px = design::render(&sol.solved, &shared.1, &preset, &ViewSpec::lamp("", e, l), n, 1.0);
        let img = image::RgbImage::from_fn(n as u32, n as u32, |x, y| { let i = (y as usize * n + x as usize) * 4; image::Rgb([px[i], px[i + 1], px[i + 2]]) });
        img.save(format!("{out}/design-render.png")).unwrap();
    }
}
