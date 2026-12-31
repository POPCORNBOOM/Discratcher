//! Adaptive DVD patterns for monochrome picture and text layers.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DvdTone {
    #[default]
    Original,
    Mixed,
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
        layer.dvd_tone = DvdTone::Mixed;
        let stored = serde_json::to_value(&layer).unwrap();
        assert_eq!(stored["dvdTone"], "mixed");
        assert_eq!(serde_json::from_value::<Layer>(stored).unwrap(), layer);
    }
}
