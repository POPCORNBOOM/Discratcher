# DVD contrast for flat layers

Select a flat monochrome picture or text layer in the hologram editor. Open **DVD contrast** under advanced settings. Original is the default. The preview shows standard grayscale. Export applies the selected method. This setting leaves color, animation, relief and CD output alone.

- **Original** uses the standard dark and light bytes with error diffusion.
- **Interleaved** keeps the dithered boundaries. Within each sync frame it replaces long light runs with a repeating `83 87` sequence and long dark runs with `A5 9E 70`.
- **Joint 0.25** selects light and dark patterns from a pair of distributions optimized together over ten lamp positions with a penalty for tone reversal. The number identifies the optimization setting.
- **Wide Light** uses a separate fixed mix. **Global** interpolates between mixes by angle relative to the layer's viewing position. Both use the same frame-centre sampling as Joint. Where a different layer owns the centre, the writer uses the middle covered sample of the run.
- **Even 24, 12 and 6** use the Joint palette. They distribute motifs across turns and 0.18 mm arcs, and diffuse the tone error separately for each layer within an ECC block. Each decision covers the specified number of bytes unless a boundary intervenes. A tail shorter than half that length joins the preceding run.

The palette file contains byte sequences and normalized selection weights. Each row represents one degree for Global. Fixed mixes have one row. All methods use the configured darkness limit on the requested gray. Dithering can still produce long runs. No method guarantees a readable disc.

## Contrast and detail along the track

The five scores are simulated percentages from a prototype exporter. Higher mean and median edge contrast are better. Lower grain, flare and color shift are better. The last three columns describe the encoder. B means payload bytes in those columns.

| Method | Mean contrast ↑ | Median ↑ | Grain ↓ | Flare ↓ | Color shift ↓ | Image sample | Tone decision | Nominal decision length |
|---|---:|---:|---:|---:|---:|---|---|---:|
| A Original | 8.97 | 5.85 | 2.30 | 68.06 | 50.72 | 4 B | 1 B dither | 2.1 µm |
| B Interleaved | 9.31 | 6.90 | 2.30 | 67.48 | 49.06 | 4 B | 1 B dither | 2.1 µm |
| C Joint 0.25 | 22.49 | 21.54 | 3.32 | 51.74 | 39.33 | Slot centre | 77–91 B | 164–194 µm |
| D Wide Light | 22.31 | 21.55 | 3.03 | 55.91 | 36.49 | Slot centre | 77–91 B | 164–194 µm |
| E Global | 18.85 | 18.88 | 3.27 | 69.46 | 47.76 | Slot centre | 77–91 B | 164–194 µm |
| **F Even 24** | **22.76** | **21.67** | 2.36 | 51.38 | 38.61 | 4 B | 24 B | 51.2 µm |
| **G Even 6** | 22.22 | 21.42 | **2.11** | **50.56** | **35.50** | 4 B | 6 B | 12.8 µm |
| Even 12 (simulation only) | 22.20 | 21.26 | 2.19 | 50.93 | 37.36 | 4 B | 12 B | 25.6 µm |

**How to read the detail columns.** A and B dither each byte using one source value for four bytes. That gives the finest control here, with new image information only once per group. B replaces runs of at least eight identical tones and preserves transitions. C–E choose one tone for the payload in a sync frame, so thin lines can disappear between centres. F and G integrate four-byte samples over shorter runs. G can change tone four times as often as F. F had the strongest average edge contrast and was the visual favorite on the test disc. G had the lowest simulated grain and brightness swing. Higher contrast can make edges look sharper even with coarser spacing.

Lengths assume 16 channel bits per byte at 0.1333 µm per bit. Four contiguous bytes occupy 8.5 µm. The prototype spaced A/B samples uniformly over the sector (about 10.1 µm apart). Even uses the recorded payload positions. Gaps interrupt the track, masks can clip runs and Even folds short tails into the last decision. These figures describe along-track coding only. They do not measure optical resolution, radial detail or perceived sharpness.

### Test conditions

The simulation used one flat photo collage, unrestricted endpoints, a reference DVD spiral, six lamp directions (right, left, below, above, diagonal and near-axis) and three tilts (−4°, 0°, +4°). The observer was 350 mm away. Each pose used the same 42,930 horizontal and vertical pairs spaced 0.24 mm apart with a source difference of at least 15% after smoothing (Gaussian σ = 0.12 mm).

- Edge contrast is signed Michelson contrast, calculated as 100 × (intended bright − intended dark) / (bright + dark). Reversed edges count against the score.
- Grain is mean absolute local contrast on smooth midtones. Flare estimates brightness swings using 100 × (maximum − minimum) / (maximum + minimum) across tilts. Color shift tracks the largest change in RGB channel share.
- The model omits specular glare, groove rainbows and drive-specific encoding. The numbers compare the experimental recipes on this image. The editor defaults and different images can give different results.

The physical test used A–G in seven wedges on one MBI01RWG 20 DVD-RW at 4× with an ASUS SDRW-08D2S-U A814. All 107 sampled 32 KiB windows matched after retries. Two needed one retry and one needed two. Windows span multiple methods, so these reads cannot establish reliability by method. Keep the duty limits appropriate for your media.
