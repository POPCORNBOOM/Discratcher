//! Adaptive DVD patterns for monochrome picture and text layers.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DvdTone {
    #[default]
    Original,
    Mixed,
    Joint025,
    WideLight,
    Global,
    Even24,
    Even12,
    Even6,
}

impl DvdTone {
    pub fn original(&self) -> bool {
        *self == Self::Original
    }
}

use crate::ecma267::{DARK_BYTE, LIGHT_BYTE};

/// Replace only long stretches of the same dithered tone inside one sync frame.
/// Never move a transition or touch a byte owned by another layer. Eight bytes
/// leaves ordinary midtone dithering alone and catches the nine whites per
/// black typical of a 90% light ramp. This is a pattern choice, not a safety limit.
pub(super) fn interleave(bytes: &mut [u8], eligible: &[bool]) {
    const MIN_RUN: usize = 8;
    debug_assert_eq!(bytes.len(), eligible.len());
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        i += 1;
        if !eligible[start] {
            continue;
        }
        let tone = bytes[start];
        while i < bytes.len() && eligible[i] && bytes[i] == tone {
            i += 1;
        }
        if i - start >= MIN_RUN {
            let motif: &[u8] = match tone {
                LIGHT_BYTE => &[0x83, 0x87],
                DARK_BYTE => &[0xa5, 0x9e, 0x70],
                _ => continue,
            };
            for (b, &value) in bytes[start..i].iter_mut().zip(motif.iter().cycle()) {
                *b = value;
            }
        }
    }
}

use std::sync::LazyLock;
#[derive(Deserialize)]
struct Mix {
    motifs: Vec<Vec<u8>>,
    weights: Vec<Vec<f64>>,
}

impl Mix {
    fn pick(&self, angle: f64, mut u: f64) -> &[u8] {
        let a = angle.rem_euclid(360.0);
        let k = a as usize % self.weights.len();
        let next = (k + 1) % self.weights.len();
        for (i, (&x, &y)) in self.weights[k].iter().zip(&self.weights[next]).enumerate() {
            u -= x + (y - x) * a.fract();
            if u < 0.0 {
                return &self.motifs[i];
            }
        }
        self.motifs.last().unwrap()
    }
}

#[derive(Deserialize)]
struct Palettes {
    white: Mix,
    black: Mix,
}
#[derive(Deserialize)]
struct Tables {
    global: Palettes,
    wide: Palettes,
    joint: Palettes,
}
static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    serde_json::from_str(include_str!("dvd-tones.json")).expect("built-in DVD palettes")
});

// SplitMix64 produces reproducible choices independent of worker order.
fn threshold(offset: u64) -> f64 {
    let mut z = offset.wrapping_add(0x9e3779b97f4a7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

impl DvdTone {
    pub(super) fn pattern(self) -> bool {
        !matches!(self, Self::Original | Self::Mixed)
    }
    fn period(self) -> Option<usize> {
        match self {
            Self::Even6 => Some(6),
            Self::Even12 => Some(12),
            Self::Even24 => Some(24),
            _ => None,
        }
    }
}

/// State is local to one ECC block, separate for each flat layer.
pub(super) struct Patterns {
    residual: Vec<f32>,
}

impl Patterns {
    pub(super) fn new(modes: &[DvdTone], phase: f32) -> Self {
        Self {
            residual: modes
                .iter()
                .map(|m| phase * m.period().unwrap_or(0) as f32)
                .collect(),
        }
    }

    /// Clip to the actual covered samples. A frame can cross a mask or a layer boundary.
    pub(super) fn paint(
        &mut self,
        bytes: &mut [u8],
        samples: &[Option<(usize, f32)>],
        slot: &super::frame::FrameSlot,
        lba: u32,
        spiral: &crate::spiral::Spiral,
        flat: &super::flat::Flat,
        tone: crate::carver::Tone,
    ) {
        use crate::carver::SAMPLE_EVERY_BYTES as STEP;
        use crate::ecma267::{SECTOR_BYTES, SECTOR_CHANNEL_BITS};
        let mut i = 0;
        while i < bytes.len() {
            let first = i;
            let sample = |j: usize| samples[(slot.first + j) / STEP];
            let owner = sample(i).map(|s| s.0);
            i += STEP - (slot.first + i) % STEP;
            while i < bytes.len() && sample(i).map(|s| s.0) == owner {
                i += STEP;
            }
            let Some(p) = owner else { continue };
            let end = i.min(bytes.len());
            let mode = flat.modes[p];
            let mid = lba as f64 * SECTOR_CHANNEL_BITS as f64
                + super::frame::main_byte_bit(slot.first) as f64
                + slot.len as f64 * 8.;
            let (radius, theta) = spiral.locate(mid);
            let angle = (theta - flat.owners.pictures[p].1).to_degrees() + 90.;
            let run = &mut bytes[first..end];
            if let Some(width) = mode.period() {
                // Distribute white motifs across neighbouring turns and 0.18 mm arcs.
                use std::f64::consts::TAU;
                let turn = (theta / TAU).floor();
                let arc = (theta.rem_euclid(TAU) * radius / 0.18).floor();
                let phase = (turn * 0.618033988749895 + arc * 0.41421356237).rem_euclid(1.);
                let mut sum = [0f32; super::frame::FRAME_BYTES + 1];
                for j in 0..run.len() {
                    sum[j + 1] = sum[j] + sample(first + j).unwrap().1 / 255.;
                }
                diffuse(run, &sum, width, &mut self.residual[p], phase);
            } else {
                let r = radius / (2. * spiral.params.ro);
                let centre = flat
                    .sample_owned(r * theta.cos(), r * theta.sin())
                    .filter(|v| v.0 == p);
                let grey = centre.map_or_else(
                    || sample((first + end) / 2).unwrap().1,
                    |v| v.1.max(tone.min_luma),
                );
                let offset = lba as u64 * SECTOR_BYTES as u64 + slot.first as u64;
                let white = threshold(offset ^ (1 << 63)) < grey as f64 / 255.;
                let table = match mode {
                    DvdTone::Global => &TABLES.global,
                    DvdTone::WideLight => &TABLES.wide,
                    DvdTone::Joint025 => &TABLES.joint,
                    _ => unreachable!(),
                };
                let mix = if white { &table.white } else { &table.black };
                repeat(run, mix.pick(angle, threshold(offset)));
            }
        }
    }
}

fn repeat(run: &mut [u8], motif: &[u8]) {
    for (b, &v) in run.iter_mut().zip(motif.iter().cycle()) {
        *b = v;
    }
}

fn diffuse(run: &mut [u8], sum: &[f32], width: usize, error: &mut f32, phase: f64) {
    let table = &TABLES.joint;
    let pair = [table.black.pick(0., phase), table.white.pick(0., phase)];
    let mut start = 0;
    while start < run.len() {
        // Fold a short tail into the last decision. Carry the error in bytes.
        let end = if run.len() - start < width + width / 2 {
            run.len()
        } else {
            start + width
        };
        let count = (end - start) as f32;
        *error += sum[end] - sum[start];
        let white = *error >= count / 2.;
        if white {
            *error -= count;
        }
        repeat(&mut run[start..end], pair[white as usize]);
        start = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_lines_survive_at_every_offset_and_full_tones_match_the_chart() {
        for len in [77, 79, 81, 91] {
            for (background, line, motif) in [
                (LIGHT_BYTE, DARK_BYTE, &[0x83, 0x87][..]),
                (DARK_BYTE, LIGHT_BYTE, &[0xa5, 0x9e, 0x70][..]),
            ] {
                let mut bytes = vec![background; len];
                let mask = vec![true; len];
                interleave(&mut bytes, &mask);
                assert!(bytes.iter().eq(motif.iter().cycle().take(len)));
                for at in 0..=len - 4 {
                    bytes.fill(background);
                    bytes[at..at + 4].fill(line);
                    interleave(&mut bytes, &mask);
                    for (i, &b) in bytes.iter().enumerate() {
                        assert_eq!(
                            matches!(b, LIGHT_BYTE | 0x83 | 0x87),
                            ((at..at + 4).contains(&i)) == (line == LIGHT_BYTE)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn leave_other_layers_and_short_runs_alone() {
        let mut bytes = [LIGHT_BYTE; 24];
        let mut mask = [true; 24];
        mask[7..12].fill(false);
        interleave(&mut bytes, &mask);
        assert_eq!(&bytes[..12], &[LIGHT_BYTE; 12]);
        assert_eq!(&bytes[12..16], &[0x83, 0x87, 0x83, 0x87]);
        for grey in 38..=217 {
            let mut run = [0; 91];
            crate::carver::tone_run(
                crate::carver::Tone::from_duty(1.),
                grey as f32,
                &mut 0.,
                &mut run,
            );
            let original = run;
            interleave(&mut run, &[true; 91]);
            assert_eq!(run, original);
        }
    }

    #[test]
    fn picture_modes_round_trip_and_default_to_original() {
        use crate::artwork::Layer;
        let mut layer = Layer::plain();
        let original = serde_json::to_value(&layer).unwrap();
        assert!(original.get("dvdTone").is_none());
        assert_eq!(
            serde_json::from_value::<Layer>(original).unwrap().dvd_tone,
            DvdTone::Original
        );
        for name in [
            "mixed",
            "joint025",
            "wideLight",
            "global",
            "even24",
            "even12",
            "even6",
        ] {
            layer.dvd_tone = serde_json::from_value(serde_json::json!(name)).unwrap();
            let stored = serde_json::to_value(&layer).unwrap();
            assert_eq!(stored["dvdTone"], name);
            assert_eq!(serde_json::from_value::<Layer>(stored).unwrap(), layer);
        }
    }
    #[test]
    fn palettes_are_normalized_and_have_complete_motifs() {
        for palette in [&TABLES.global, &TABLES.wide, &TABLES.joint] {
            for mix in [&palette.black, &palette.white] {
                assert!(matches!(mix.weights.len(), 1 | 360));
                assert!(mix.motifs.iter().all(|m| !m.is_empty()));
                for row in &mix.weights {
                    assert_eq!(row.len(), mix.motifs.len());
                    assert!(row.iter().all(|&w| w >= 0.));
                    assert!((row.iter().sum::<f64>() - 1.).abs() < 1e-6);
                }
            }
        }
    }

    #[test]
    fn even_preserves_endpoints_and_carries_fractional_duty() {
        for width in [6, 12, 24] {
            for luma in [0., 0.31, 0.5, 1.] {
                let mut error = 0.;
                for len in [77, 79, 81, 91].into_iter().cycle().take(100) {
                    let sum: Vec<_> = (0..=len).map(|i| i as f32 * luma).collect();
                    let mut run = vec![0; len];
                    diffuse(&mut run, &sum, width, &mut error, 0.5);
                    assert!(error.abs() <= width as f32 * 0.75);
                    if luma == 0. || luma == 1. {
                        let mix = if luma == 0. {
                            &TABLES.joint.black
                        } else {
                            &TABLES.joint.white
                        };
                        assert_eq!(error, 0.);
                        assert!(run.iter().all(|b| mix.pick(0., 0.5).contains(b)));
                    }
                }
            }
        }
    }
}
