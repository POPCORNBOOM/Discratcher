//! Precomputed DVD mark mixtures for monochrome picture and text layers.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DvdTone {
    #[default]
    Original,
    Mixed,
}

// SplitMix64 produces reproducible choices independent of worker order.
fn threshold(offset: u64) -> f64 {
    let mut z = offset.wrapping_add(0x9e3779b97f4a7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

impl DvdTone {
    pub fn original(&self) -> bool {
        *self == Self::Original
    }

    /// Keep a motif intact through the main-data portion of one sync frame.
    pub(super) fn fill(self, light: f32, offset: u64, slot: &mut [u8]) {
        debug_assert_eq!(self, Self::Mixed);
        let white = threshold(offset ^ (1 << 63)) < f64::from(light) / 255.;
        let motif: &[u8] = if white { &[0x83, 0x87] } else { &[0xa5, 0x9e, 0x70] };
        for (byte, &value) in slot.iter_mut().zip(motif.iter().cycle()) {
            *byte = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleave_complete_runs_and_preserve_endpoints() {
        for len in [81, 91] {
            let mut whites = 0;
            for offset in 0..4096 {
                let fill = |light| {
                    let mut run = vec![0; len];
                    DvdTone::Mixed.fill(light, offset, &mut run);
                    run
                };
                let (black, grey, white) = (fill(0.), fill(127.5), fill(255.));
                assert!(black.iter().eq([0xa5, 0x9e, 0x70].iter().cycle().take(len)));
                assert!(white.iter().eq([0x83, 0x87].iter().cycle().take(len)));
                assert!(grey == black || grey == white);
                whites += usize::from(grey == white);
            }
            assert!((1900..2200).contains(&whites));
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
