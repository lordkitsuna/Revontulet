# Filters

What each does is in the documentation of `FiltersExt`, and the reasons are in
decision 0014. This file holds how they were tested and how fast they are.

## Compared with zimg

On 2026-12-29, against FFmpeg 8.1's `zscale`, which uses zimg, on one 720p frame
of a fractal with noise, without dithering:

- `resize` in 8 bits with Spline36, Lanczos, bicubic and bilinear: no sample
  differs by more than 1, and fewer than 0.4% differ at all.
- `convert` from limited 8 bits to full 16 bits: equal.
- Moving chroma from left to centre: no sample differs by more than 1.
- To 4:4:4 in 10 bits, and to the matrix of BT.601 in 8 bits: at most 3 and 4
  apart. Fewer than 8% and 0.4% of the samples differ.
- To BT.2020 in 10 bits: against the same formulas in double precision, 0.003% of
  the Y samples of `convert` are off by one, and 24% of those of zimg.
- To RGB, linear light, BT.2020 and DCI-P3 in floats: at most 0.009 apart for
  colours from 0 to 1. Outside, zimg turns negative light into 0. `convert`
  keeps it.
- zimg also applies its kernel to planes that keep their size, so Mitchell's
  bicubic blurs them. `resize` and `convert` leave such planes alone.

## Formulas

`calculate` does what `Expr` does in VapourSynth, and in part what akarin's version adds.
Formulas are Rust values (decision 0021). Workflow files write them as text, with the step
`formula` (decision 0040). This is how to write what `Expr` has in Rust:

| `std.Expr` | `calculate` |
|---|---|
| `x`, `y`, `z` | `Formula::clip(0)`, `(1)`, `(2)` |
| `+ - * /`, `abs`, `sqrt`, `exp`, `log` | the same operators, `.abs()`, `.sqrt()`, `.exp()`, `.ln()` |
| `pow`, `min`, `max` | `.pow(..)`, `.min(..)`, `.max(..)` |
| `a b > c d ?` | `a.is_above(b).choose(c, d)` |
| `<`, `>=`, `<=`, `=` | `.is_below(..)`, `.is_at_least(..)`, `.is_at_most(..)`, `.is_equal_to(..)` |
| `and`, `or`, `not` | `&`, <code>&#124;</code>, `!` |
| `a b xor` | <code>(&a &#124; &b) & !(&a & &b)</code> |
| `dup`, `swap` | a Rust variable |
| an empty text for a plane | `PlaneFormulas::new([Some(..), None, None])` |

| `akarin.Expr` | `calculate` |
|---|---|
| `x[-1,2]` | `SampleRead::clip(0).shifted(-1, 2)` |
| `X`, `Y`, `N`, `width`, `height` | `Formula::column()`, `row()`, `frame()`, `width()`, `height()` |
| `x[]` | `SampleRead::clip(0).at(column, row)` |
| `sin`, `cos`, `floor`, `round`, `trunc`, `clamp` | `.sin()`, `.cos()`, `.floor()`, `.round()`, `.trunc()`, `.clamp(.., ..)` |
| `**`, `%` | `.pow(..)`, `%` |
| `sort3`, `sort5` and so on | `Formula::sorted([..])`, the smallest first |
| variables | Rust variables |
| `x[-1,2]:m`, mirrored edges | `SampleRead::clip(0).at(..)` with a place that turns back, as below |
| `x.Prop`, operations on bits | missing |

`SampleRead::clip(0).later(1)` reads another frame, for which neither has a word.

Some filters are one formula here. `AdaptiveBinarize(clip, blurred, c)` of vszip makes white where
`clip` is darker than its blurred self by `c` or more:
`(Formula::clip(1) - Formula::clip(0)).is_at_least(c).choose(255.0, 0.0)`.

This reads `right` columns beside a sample, and turns back at both edges, where the sample at the
edge comes twice:

```rust
fn mirrored(right: f32) -> Formula {
    let place = Formula::column() + right;
    let from_left = (place + 0.5).abs() - 0.5;
    let beyond = from_left.clone() - (Formula::width() - 1.0);
    let column = from_left - (beyond * 2.0 - 1.0).max(0.0);
    SampleRead::clip(0).at(column, Formula::row())
}
```

Differences:

- Numbers go from 0 to 255 in every format, where `Expr` has those of the format itself. So
  `scale` factors for more bits are to be left out. The format stays that of the first clip.
- Floats have no limited range, so black is 0 and white 255 there, and not 16 and 235.
- Halves are rounded up. `Expr` rounds them to the even number, so the mean of 0 and 1 is 0 there
  and 1 here.
- Something divided by 0 is 0, and not infinite, which is white in whole numbers.
- A comparison is no number. Write `.choose(1.0, 0.0)` for that, and `.is_above(0.0)` for a number
  that `Expr` takes as true.

## Masks, planes and order

The rest of the small functions of VapourSynth that scripts are made of:

| VapourSynth | Here |
|---|---|
| `Maximum`, `Minimum`, `mt_expand_multi`, `mt_inpand_multi` | `grow`, `shrink` |
| `PlaneStats`, `PlaneMinMax`, `PlaneAverage` | `plane_minimum`, `plane_maximum`, `plane_average` |
| `MaskedMerge` | `merge` |
| `BoxBlur`, a plain `TCanny` | `blur` with `Blur::Mean`, `Blur::Gaussian` |
| `Convolution`, `Sobel`, `Prewitt` | `SampleRead::weighted` in a formula |
| `Merge`, `MakeDiff`, `MergeDiff`, `Binarize`, `Invert`, `Levels`, `Limiter`, `Lut` | a formula |
| `ShufflePlanes`, `SplitPlanes` | `plane`, `join_planes` |
| `SelectEvery`, `Interleave`, `Reverse`, `AssumeFPS` | `select_every`, `interleave`, `reverse`, `set_frame_rate` |
| `Loop`, `FreezeFrames`, `DuplicateFrames`, `DeleteFrames`, `ReplaceFrames` | `rearrange`; in workflow files `replace_frames`, `remove_frames` and `freeze_frames` |
| `FrameEval` | `pick_by` |
| `StackHorizontal`, `StackVertical`, `AddBorders` | `stack`, `add_borders` |
| `FlipHorizontal`, `FlipVertical`, `Turn180`, `Transpose` | `turn` |

Differences, on purpose:

- Beyond the edges the last sample repeats, as in `BoxBlur`. `Convolution` mirrors the picture,
  which differs for 5 weights in a row or more.
- `blur` rounds once, at the end. `BoxBlur` rounds more often, and then gives 74 for 73.3.
- `grow` and `shrink` go as far across as down, and have no `threshold`. The passes of `BoxBlur`
  are missing: blur again.
- A grey mask counts for all planes. Without scaling its place by the chroma location, it is
  about half a chroma sample off in 4:2:0 at most.
- Values are always from 0 to 255, also the colour of `add_borders`.
- `turn` refuses pictures whose colours would lie where no frame can state it. The filters of
  VapourSynth leave the statement as it was, and the colours are off by a sample of brightness.
- What `PlaneStats` writes into properties fills the planes of a clip here, for formulas to read.
  Whole numbers round the average. How much two clips differ is the average of a formula, but
  `convert` both to floats before that: a mean difference of a third of a step would round to 0.
  `PlaneMinMax` can leave out a share of the samples, and `PlaneAverage` some values, which is
  missing.
- No script is called for a frame, as `FrameEval` does it. `pick_by` shows one of several clips by a
  number that filters calculate from the picture, and only that clip makes its frame.

Pixels are not square on a DVD. Frames say so in `pixel_aspect`, and `resize` changes that so that
the picture keeps its proportions. A wide DVD gets square pixels with `resize(854, 480, ...)`. If a
file does not say it, `set_pixel_aspect` does (decision 0032).

## The smoothing plugin

`plugins/smooth` rebuilds filters known from VapourSynth. Licences of what it
follows: RemoveGrain (WTFPL), FluxSmooth (public domain), TemporalMedian (ISC),
TTempSmooth (GPL-3.0-or-later), vszip (MIT), Checkmate (MIT), zsmooth (MIT). `bilateral` and
`median` follow the textbook.

On 2026-12-29, on one frame of a pattern with noise in 8 bits:

- `remove_grain`, all modes, and `median`: equal to FFmpeg 8.1's filters.
- `repair`: equal to the original's plain C++ code, except for modes 20 and 23.
  There that code and its SSE version disagree. `repair` does what the SSE
  version does, which nearly everyone has used.
- `temporal_smooth`, with a guide and without (on 2026-12-31, in 8 and 16 bits): equal to zsmooth's
  `TTempSmooth` without scene detection, but for rounding.
- `interquartile_mean`, `smart_median`, `degrain_median` and `temporal_repair` (on 2026-12-31, in 8
  and 10 bits and floats, all modes): equal to zsmooth 0.20.1, but for rounding in whole numbers
  of `interquartile_mean`.
- `remove_dot_crawl` (on 2026-12-31): equal to `Checkmate` of vszip but for its cutting numbers off.
  With the defaults that makes the picture up to 1.4 steps darker, and with a large `fade` up to 3.
  On a pattern with the dot crawl of NTSC, the mean error fell from 8.4 steps to 2.0. Of the dots
  of PAL, about a quarter goes away.
- `bilateral`: equal to its formula in double precision. FFmpeg's is a fast
  approximation and up to 9 steps away.

Differences from the originals, on purpose:

- Filters over time use the current frame where one is missing at the ends of a
  clip. The original of `temporal_median` leaves such frames unfiltered, and
  TTempSmooth repeats the first or last one.
- `interquartile_mean`, `smart_median` and `temporal_repair` do not mirror the picture at its edges.
- `degrain_median` also changes the first and the last frame, but less, and not with mode 5.
- The modes 2, 1, 0, 3 and 4 of TemporalRepair have names: `LargestChange`,
  `AreaRange`, `Range`, `SmallerChange` and `Near`.
- In floats, `degrain_median` and `temporal_repair` do the same with U and V as in whole numbers.
  The originals hold differences in them to numbers meant for samples. They
  also hold brightness to 0 to 1, which these two do not.
- Limits and thresholds of these four are in steps of 8-bit video, of which 255 make the largest
  number. The original takes 256 for `smart_median`. Settings for single planes are missing, but for
  `chroma_most_change`.
- `same_row = false` is `norow` of DegrainMedian.
- `remove_dot_crawl` takes all formats, not only 8 bits. `threshold`, `fade` and `still_threshold`
  are `thr`, `tmax` and `tthr2`. For a frame two away that does not exist, it takes the current one,
  not the first or last one.
- Mode 2 of `vertical_cleaner` also works on the two rows at the top and bottom.
- In floats, TTempSmooth's thresholds are 1/256 for each step, here 1/255.
- They look at most 6 frames to each side, because a shader reads 14 pictures.
- `guide` of `temporal_smooth` is TTempSmooth's `pfclip`. With it, at most 3 frames to each side
  count, as two pictures are read for each.
- TTempSmooth's scene detection (`scthresh`) and `fp=False` are missing. At another scene, samples
  that differ by `threshold` or more stop the mean, as with anything that changes. The others
  look nearly the same, but with a high threshold some of the other scene can show. With a guide,
  that is about the guide's samples: it has to show the other scene too.
- With a guide, a sample of the clip that is no number spreads to the frames around, as it is not
  compared. The original does the same.

`limit_change` follows `LimitFilter` of vszip. `dark_thr`, `bright_thr`, `elast` and `ref` are
`darker`, `brighter`, `softness` and `guide`. Tests on 2026-12-30 hold it to results of the
original on ramps: equal in 8 and 10 bits, and in floats but for rounding. Differences on purpose:

- With more than 8 bits, the original rounds thresholds to whole steps of the format. So 1.1 counts as
  1 in 10 bits there, and as 1.1 here.
- A step of 8-bit video is 4 in 10 bits and 256 in 16 bits here. In the original it is 1023/255 and
  257 for full range, which RGB nearly always has.
- All planes get the same settings, and a `softness` below 1 is refused.

## The sharpening plugin

`plugins/sharpen` has `contrast_adaptive_sharpen`, after CAS (MIT), and
`warp_sharp`, after aWarpSharp2 (ISC).

On 2026-12-29, on a pattern with noise in 8 and 10 bits, 4:2:0 with chroma on the
left: equal to the originals' plain C++ code. That covers three strengths of CAS,
and both blurs of aWarpSharp2 at two depths each.

Differences from the originals, on purpose:

- `blur_passes` is 2 by default with both blurs. The original takes 3 for type 1.
- Both take floats, and `warp_sharp` does not round between steps there.
- `warp_sharp` knows every chroma location, and takes it from the frame. For
  chroma in the centre of 4:2:0, the original rounds the edge mask twice, this
  plugin once.
- A second clip with an edge mask, and a picture four times as large, are missing.

## The grain plugin

`plugins/grain` has `add_grain`, with the settings of AddGrain; `deband`, after
neo_f3kdb (GPL-2.0-or-later); `grain_mask`, after adaptivegrain (MIT); and `film_grain`.

On 2026-12-29:

- `deband`, with the random distances it uses given to neo_f3kdb's plain C++ code:
  equal in sample modes 1 to 4, with both kinds of comparison, in 8 and 10 bits,
  on a pattern with noise. So is `detail` without `is_gradual`, mode 5, on a frame of film with
  banding (2026-12-31). For modes 6 and 7 at most 0.6 % of the samples differed there, by one step:
  the original takes a rough shortcut for the curve on which it fades out.
- `grain_mask`: its curve matches numbers from the original's own test.

Differences from the originals, on purpose:

- Random numbers come from another generator, which gives the same on the CPU and
  the GPU. Nothing is stored, and every frame gets new grain.
- `add_grain` takes the strength, not its square. Correlation leaves the strength
  as it is, and stops at 0.9.
- `add_grain` can make grain depend on brightness itself, so `grain_mask` is only
  for looking at.
- `deband` keeps the bit depth, and always dithers with the ordered pattern. It adds no grain:
  `add_grain` after it does. Without grain the result never leaves the range of the samples around,
  so `keep_tv_range` would change nothing in video that keeps to it.
- Modes 5 to 7 are `detail`, which works with all four ways to pick samples. With `Cross` it is
  as in the original. Its limits count in thresholds of the plane, for all planes alike. Mode 5
  can boost slopes too.
- `grain_mask` measures the mean of the frame itself.

`detail` keeps `deband` away from what is not banding. On 2026-12-31 it was tried on a made gradient
in 8 bits, and on the brightness of one frame each from the ten pieces of film that the motion
plugin was measured on. Banding is the root mean square of the difference from the true gradient, in
steps, for means over 9 by 9 samples. The film has little banding, so there less change is better:

| 8 bits | Banding left | Change to film | Samples changed |
|---|---|---|---|
| Before | 0.151 | | |
| `Square`, threshold 1 (the default) | 0.031 | 0.24 | 5.6 % |
| `Cross`, threshold 1 | 0.036 | 0.21 | 4.6 % |
| `Cross` with `detail`, threshold 1 | 0.151 | 0 | 0 |
| The same with `slopes` | 0.036 | 0.07 | 0.5 % |
| `Cross`, threshold 2 | 0.036 | 0.44 | 17.9 % |
| `Cross` with `detail`, threshold 2 | 0.036 | 0.09 | 0.8 % |
| The same with `slopes` | 0.036 | 0.13 | 1.6 % |

In 8 bits a threshold of 1 with `detail` does nothing without `slopes`, as a step of banding is 1 and
a difference has to be smaller. `is_gradual` made no difference in this table. At 1080p `detail`
costs no more than `deband` alone, and `slopes` 1 ms more on an Arc A750.

`film_grain` draws the picture anew from grains, by the model of the paper "A Stochastic Film Grain
Model for Resolution-Independent Rendering" (Newson, Delon and Galerne, 2017), as `FGrain` of vszip
and vs-fgrain-cuda do. The algorithm is another one. Tests hold it to what the model predicts,
worked out on its own: for five pairs of radius and blur, at three brightnesses each, the mean is
right and the strength of the grain within 10 % (2026-12-31). What differs from the paper:

- Points on a regular grid are looked at, and not random ones. The blur comes after that, over squares
  of half a sample. So there is less noise that does not come from the grains.
- All grains have the same radius. In the paper it can vary (`grain_radius_std`).
- White counts as 99.96 % covered, as it would need endlessly many grains. The rest shows with large
  grains and little blur: at `radius` 1 and `blur` 0.3, one of 250 samples in plain white is darker
  than 98 %, and some are nearly black.
- 4096 brightnesses are told apart. Floats below 0 count as black, as does what is no number, and
  those above 1 as white.
- In places brighter than 85 % the grain is stronger than the model says if `radius` is below about
  0.4: 10 % at 97 % brightness. There is little grain there.
- Brightness is taken as it is stored, and not as light.

| 1080p, 8-bit 4:2:0, ms per frame | Radeon RX 6800 XT | Arc A750 |
|---|---|---|
| no filter | 1.1 | 2.4 |
| `add_grain` | 0.9 | 2.5 |
| `film_grain`, `radius` 0.05 | 57 | 68 |
| `film_grain`, `radius` 0.1 | 20 | 25 |
| `film_grain`, `radius` 0.3 | 6.2 | 9.6 |
| `film_grain`, `radius` 1 | 3.8 | 7.6 |

Grains reach beyond the sample whose brightness made them, as in the paper. So fine dark detail
between bright samples gets brighter: a checkerboard of black and white samples, with a mean of 0.5,
has one of 0.62 after `film_grain` with its defaults, and of 0.98 at `radius` 1.

On the CPU it is slow: 1080p takes some seconds for each frame. A 4K frame needs about 130 MB of
working memory on the GPU.

The grain is strongest in the middle greys. Its strength grows with `radius` and falls with `blur`:
about in step with both, as long as the grains are much smaller than the blur.

## The edges plugin

`plugins/edges` has `deblock`, after Deblock (GPL-2.0-or-later), `edge_mask` and `canny`, after
TCanny (GPL-3.0-or-later), `remove_mosquito_noise`, after MosquitoNR (GPL-2.0-or-later) in
vszip (MIT), and `match_edge_lines`, after EdgeFixer (WTFPL).

On 2026-12-29, on a pattern with blocks and noise whose size is no multiple of 4,
in 8 and 10 bits, compared with the originals' plain C++ code:

- `deblock`: equal at three strengths.
- `canny`: equal with all six operators it takes, but for one sample with Kroon,
  where two slopes are nearly the same.
- `edge_mask`: equal with five of the seven operators. With Sobel and Kroon, 6 of
  57,000 samples are one step off.
- `remove_mosquito_noise` (on 2026-12-31, against vszip): equal in floats, and at most one step off
  in 8 and 16 bits, where the original rounds between its steps.

Differences from the originals, on purpose:

- `blur` is in luma samples. TCanny also takes one for each direction and plane.
- Following edges in `canny` runs on the CPU: an edge can wind through the whole
  picture, and each sample depends on the one before.
- `canny` treats slopes as equal if they differ by less than 1 in 100,000. In
  TCanny rounding decides then whether an edge is one or two samples wide.
- TCanny without edge detection, as a plain blur, is missing.
- `strength` and `restore` of `remove_mosquito_noise` go from 0 to 1, not to 32 and 128. There is one
  `radius` and `strength` for all planes. Floats are not held to 0 to 1. A sample that is infinite
  or no number spoils up to 49 around it.

`match_edge_lines` was compared with EdgeFixer's C code on 2027-01-02, on 20 frames of a 1080p film in
10 bits. For one line, 1 of 37,564 samples is one step off. For several lines, up to 4 % are, as
EdgeFixer rounds after each line. It also has the limit of `bbmod`, and repairs rows by what is between
the dirty columns. EdgeFixer and `bbmod` let those spoil the rows.

This is the PSNR of the 64 columns at the left of 30 frames of that film, after two of them were made
darker and flatter, by the same amount all along or by one that changes:

| `radius` | Even dirt | Dirt that changes |
|---|---|---|
| not repaired | 32.3 | 33.1 |
| `none`, the default | 53.9 | 38.9 |
| 200 | 51.8 | 42.6 |
| 64 | 49.7 | 48.0 |
| 30 | 48.2 | 48.0 |
| 15 | 47.4 | 47.3 |

With two lines on each side it takes 3 ms of an Arc A750 for a 1080p frame.

`remove_mosquito_noise` does little to a single frame. This is the mean of 10 clips in 1080p,
compressed with MPEG-2 at 6 Mbit/s, before and after. How much calmer they look when playing was not
measured. At full strength, fine lines suffer.

| Measure | Before | `strength` 0.25 | 0.5 | 1 |
|---|---|---|---|---|
| SSIMULACRA2 (more is better) | 35.85 | 35.94 | 35.98 | 35.66 |
| Butteraugli (less is better) | 2.808 | 2.799 | 2.791 | 2.800 |
| XPSNR in dB (more is better) | 37.00 | 37.06 | 37.09 | 37.00 |
| PSNR in dB (more is better) | 36.42 | 36.49 | 36.49 | 36.22 |

## The descale plugin

`plugins/descale` has `descale`, after Descale (MIT). The original solves for one
sample after the other. Here each sample is a weighted sum, whose weights are
worked out once, when the filter is made.

On 2026-12-29, from 320x180 to 214x120 in floats, compared with the original's
plain C code: seven kernels with each kind of edge, and with a shifted area, are at
most 0.000004 apart.

Differences from the original, on purpose:

- What cannot be undone is an error. The original gives noise then.
- Samples outside of the area, or hardly inside, repeat the nearest known one. In
  the original they are 0 or can be noise.
- It does not take 4:2:0 and 4:2:2, or black edges in integer YUV.
- There is no way to force a direction that keeps its size, and no kernel made by
  the script.

## The colour plugin

`plugins/colour` has `tweak`, after adjust (WTFPL), `tone_map`, after tonemap
(GPL-2.0-or-later), `hdr_to_sdr`, after libplacebo (LGPL-2.1-or-later), `retinex`
and `retinex_rgb`, after MSRCP and MSRCR of Retinex (GPL-3.0-or-later), and `clahe`,
after CLAHE of vszip (MIT).

`hdr_to_sdr` is the one to take for making ordinary video of HDR: it follows the
brightness of each scene and keeps the hue of bright places. `convert` goes before it,
to RGB in floats with the curve as it is, and after it, to YUV. `tone_map` is simpler:
one curve for the whole clip, and for red, green and blue apart. Start with the default curve,
`Spline`. `Bt2390` keeps more of the brightness as it was made, and `Clip` shows what is lost
without any curve.

```rust
let mut to_rgb = Conversion::default();
to_rgb.sample = Some(SampleFormat::F32);
to_rgb.layout = Some(PlaneLayout::Rgb);
let mut to_yuv = Conversion::default();
to_yuv.sample = Some(SampleFormat::U8);
to_yuv.layout = Some(PlaneLayout::Yuv420);
to_yuv.colour.matrix = MatrixCoefficients::Bt709;
to_yuv.colour.range = ColourRange::Limited;
to_yuv.colour.chroma_location = ChromaLocation::Left;
let sdr = hdr
    .convert(&to_rgb)?
    .hdr_to_sdr(&HdrToSdrSettings::default())?
    .convert(&to_yuv)?;
```

- `tweak` and `tone_map` follow the originals' formulas, apart from what is listed
  below. Tests hold their numbers.
- `retinex` and `retinex_rgb` were compared on 2026-12-29 with the original's plain
  C++ code, on a pattern with noise of 320x180 in 8 bits. They are 0.4 to 2.3 steps
  apart on average, and 33 at most. The original blurs with a fast approximation.
  With an exact Gaussian in its place, that is 0.2 to 1.4 steps, and 18 at most.
  What is left comes from the edges of the frame: this blurs a smaller picture, and
  beyond its edges the mean of a block repeats, not one sample.
- `clahe` was compared with vszip's on 2026-12-31, on 800x512 in 8 bits with four settings. They are
  at most 1 step apart with the defaults, and at most 3 with tiles of 100x102: the original spreads
  what it cuts off unevenly, which matters for small tiles.

- `hdr_to_sdr` follows version 7.360.1 of libplacebo. With the `spline` curve and the `perceptual`
  mapping it was compared with 7.349 on 2026-12-31, on patterns of 512x512 with peaks from 60 to
  10000 candela per square metre. They are 0.02 to 0.1 steps of 8-bit video apart on average, and up
  to 5 where one of the three colours is nearly black. A scene with a peak below 203 is about 1 step
  darker, as 7.360.1 changed that; with the older limit it was 0.05 apart too.
  HLG is shown as on a screen of 1000 candela per square metre, and was 0.04 apart.
  The other curves were at most 1.6 steps apart on a small picture of all hues, and 0.17 to 0.27 on
  average, of which rounding the original to 8 bits is 0.25.
  The other mappings of colours were 0.12 to 0.15 apart on average on the same picture, which is no
  more than from rounding. Single samples were up to 8 apart with `Relative` and 12 with `Highlight`,
  where the table jumps from one colour to the next. `SoftClip`, which ffmpeg does not offer, was
  compared by its numbers, and was within 0.0011 on a scale from 0 to 1, as were all others.
  With `detail`, which is `contrast_recovery`, they were at most 1.5 apart on waves of 96x64, and up
  to 10 near the edges: the original mirrors the picture there, and here the last sample repeats.
  The original was not the same each time it ran on a software GPU if the size of the picture
  could not be divided by that of the details, so sizes of 2, 4 and 8 were compared.
  On five clips of real film they were 0.3 to 0.9 apart, and up to 7 in the mean where a scene slowly
  got darker, as they average over time in another way.

Differences from the originals, on purpose:

- Frames in integers have to state their colour range.
- `hdr_to_sdr` averages the brightness over a fixed number of frames before, not over all that came
  before, so a frame is the same wherever a script starts. A frame of another scene ends that
  average, and black bars do not make it more careful about that. As in the original, bars do
  count for the mean in HLG, whose black is as bright as that of the screen. The peak is the brightest sample, while ffmpeg's filter leaves out the brightest 0.005 %.
  Which colours a video uses is a setting, and is not read from its metadata. Settings for
  the mappings (`gamut_constants`), the curve `st2094-40`, which needs the metadata of HDR10+, Dolby Vision, and going from
  ordinary video to HDR are missing.
- `tweak` measures contrast from the black of that range, and holds samples to it.
  The original does so for limited range alone, and measures from 0 if `coring` is
  off. `brightness` is in steps of 8-bit video in every format, floats too.
- `tone_map` turns negative light into 0 and holds the result to 1. It also reads PQ,
  since `convert` does not go from HDR to linear light (decision 0014). HLG is
  missing there, but `hdr_to_sdr` takes it.
- `retinex` keeps frames of one colour as they are. The original turns black of
  limited range into grey. It always looks for the ends in 4096 bins, and takes
  floats too.
- `clahe` leaves U and V alone, and keeps the colour range. The original equalizes them too, from 0 to
  the largest number, and states full range. `clahe` counts 256 levels in full range and 220 in
  limited range, whatever the format, with straight lines in between. In more than 8 bits, the
  original counts as many as the format has, which was up to 11 steps of 8-bit video apart with
  large tiles, and 27 with a limit of 2. When a frame of one colour slowly gets brighter in more
  than 8 bits, the result goes back by a few steps now and then.

## The fields plugin

`plugins/fields` has `bwdif`, after VapourSynth-Bwdif (LGPL-3.0-or-later), and
`yadif`, after FFmpeg's vf_yadif (LGPL-2.1-or-later). `choose_fields` does what
fieldhint does, without a file, and was written without its code.

Tests compare both deinterlacers with FFmpeg's, in 8, 10 and 16 bits, for either
field order and with one or two frames for each frame. `yadif` is equal, on the CPU
and on the GPU. So is `bwdif`, but for two places where FFmpeg's differs from
VapourSynth's:

- FFmpeg makes the first and last frame from one field, and the other repeats a frame.
- Above 8 bits, FFmpeg 8 treats the second row and the last but one as the outermost.
  FFmpeg 7 does not. A test holds the original's numbers there.

Differences from the originals, on purpose:

- The field order comes from the frames. Without it, or an `order`, there is an
  error. An `order` replaces what the frames state. The original of `bwdif` prefers
  what they state.
- Frames that state to be progressive stay as they are.

`tdeint` deinterlaces after VapourSynth-TDeintMod (GPL-2.0-or-later). Tests hold it to
checksums of what the original's own C++ code makes, on the CPU and on the GPU: in 8-bit
4:2:0 for 22 changes of settings, and with default settings in 4:2:2, 4:4:4 and 10 bits.
Differences on purpose:

- The field order works as in `bwdif`, and progressive frames stay as they are.
- By default it makes a frame of each field, which is `mode` 1 there and not the default.
- `length` can be 16 at most, where the original has no limit.
- With one frame for each frame, the first field is always the one that stays. The
  original can keep the second (`field`).
- `planes` is missing.
- A step of 8-bit video is 256 steps in 16 bits, and not 257.
- Fixed thresholds in place of the contrast (`mtql` and so on) are missing. With
  `detects_motion` off it does what the original does if all of them are -2, but also
  fills in the row at the edge.
- `show` is missing.
- `IsCombed` is `combed_frames` in `crates/revontulet-scripts`.

`match_fields` and `decimate` undo telecine, after VFM and VDecimate of vivtc
(LGPL-2.1-or-later). Tests hold these results, on the CPU and on the GPU:

- On clean telecine, `match_fields` gives the same frames as FFmpeg 7's
  `fieldmatch` in all 6 modes and with all 3 kinds of comb check.
- On fields that match badly, FFmpeg decides otherwise than the original's C++ code.
  There `match_fields` makes the original's choice for all 24 frames, with each of 13
  settings.
- `decimate` gives the same frames as FFmpeg's.

On 1600 frames of television, which no test holds, `match_fields` chose other fields than FFmpeg in
one frame, where the fields of both were almost the same. `decimate` removed another frame in one
cycle, the first, where the first two frames were almost the same.

Differences from the originals, on purpose:

- The field order works as in `bwdif`, and progressive frames stay as they are.
- The originals note on each frame whether it is combed, for the script to act on. A
  filter on the GPU cannot, so `match_fields` takes a `fallback` clip and uses its
  frame instead. The metrics cannot be read either.
- A `comb_threshold` of -1, which calls everything combed, is missing.
- The frames of a cycle share its time equally. The original does so in proportion to
  what they had, which on the GPU is not known either.
- If the last cycle is not complete, all its frames stay.
- Files with corrections (`ovr`) are missing. `choose_fields` can do that.
- Both also take floats, and compare them as 16-bit numbers.

TIVTC is the older version of the same idea. Its filters that write and read files of
metrics in two passes are missing.

## The doubling plugin

`plugins/doubling` has filters that fill in every second row. `rows` says which: those
of a picture of twice the height or width, one field of each frame, or the rows between those of
each field of interlaced video.

`sangnom` follows vapoursynth-sangnom (MIT). The original smooths each row of
differences together with the smoothed row before. A GPU cannot do that, so here eight
rows count, whose shares fall by 7/16 from one to the next. Tests hold it to pictures of
the original's own C++ code. On those, a noisy edge, about 93 % of the samples made are
equal in 8 bits, and 99 % with more. On other pictures it was 89 to 94 % in 8 bits. In the
others another direction was as good but for a rounding step. The CPU
and the GPU always choose the same one from the same picture. Differences on purpose:

- Beyond the right edge the last sample repeats. The original mixes in zeros there, if the
  width is no multiple of 32, and always in the chroma of 4:2:0 and 4:2:2.
- A point between samples that would be below 0 is 0. The original makes it the largest
  number. Between pure black and white that is most of the samples.
- `threshold` is the original's `aa`, which can be any number here. For floats it is in
  steps of 1/255, and not 1/256.

`nnedi3` follows vapoursynth-nnedi3 (GPL-2.0-or-later), with the weights that all versions
of nnedi3 share. Tests hold it to numbers of the original's own C++ code, without its
faster approximations: for 16 mixes of settings, which have every window, every number of
neurons and every prescreener. All are equal, or off by the last of 16 bits. Differences
on purpose:

- Weights are not rounded to 16-bit integers, and the exponential function is exact, as
  with the original's `int16_prescreener` and `int16_predictor` off and `exp=2`. Where the
  prescreener is just undecided, this can turn the choice for a sample. So can the GPU.
- In 16 bits the original's newer prescreeners overflow at strong contrast, and take the
  cubic guess where the network is needed. These do not.
- All prescreeners also take floats.
- The cubic guess can give the largest number, which the original keeps for itself.
- `show_mask` and `combed_only` are missing.

`eedi2` follows VapourSynth-EEDI2 (GPL-2.0-or-later). Its `mthresh`, `lthresh`, `vthresh`,
`estr`, `dstr`, `maxd` and `nt` are `steepness`, `line_contrast`, `variance`, `erode_below`,
`dilate_from`, `most_reach` and `tolerance`, and `pp` is `checks_directions` and `checks_corners`.
All of it is whole numbers, so the CPU and the GPU give the same. Tests hold it to sums of
the original's own C++ code for 21 mixes of settings and pictures. For those the code got the
first four of these differences, and then all are equal. Differences on purpose:

- One step of the original compares each direction with the one to its left, which the same
  step may just have replaced. A GPU does all at once, so here that is always the direction
  from before the step. On three test pictures this changed up to 1.5 % of the samples made.
- With more than 8 bits, the original rounds the sum of nine or six samples differently from
  their squares. So its measure for flat places is off both ways: it misses edges, and sees
  some that are not there. Here it is as exact as in 8 bits. This can change many samples.
- Near the sides the original compares samples beyond the picture, and gets whatever is in
  memory there. Here the last sample repeats.
- With `pp=2` the original looks for the directions used in rows that nothing has written.
- An edge gets directions for a part without any from both ends of that part, if it is at
  most 64 samples long. The original has no limit. It also rounds a step in floats there.
- Settings have upper limits, and clips can be smaller than 8 by 7 samples.
- `map`, which shows the steps, is missing. Floats are refused, as in the original.

`eedi3` follows EEDI3 in vszip (MIT). Its `alpha`, `beta`, `gamma`, `nrad` and `mdis` are
`connects`, `steepens`, `straightens`, `radius` and `most_reach`. `vcheck` and `vthresh0` to
`vthresh2` are `strictness`, `difference`, `change` and `reach` of `check`, and `sclip` is `fallback`.
Tests hold it to results of the original for six mixes of settings: 0.1 to 0.5 % of the samples
made differ by more than one step with the default ones, and up to 1.8 % with a `fallback` or
others. Most of those are in rows that are nearly flat, where many paths cost nearly the same. With the
guide a third come from the eight rounds below. Differences on purpose:

- The original finds one path through each row. A GPU cannot do that, so here each 45 samples have
  a path of their own, which begins 96 samples before them and ends 96 after. On six real pictures
  this changed up to 0.02 % of the samples by more than one step.
- Costs are whole numbers, 64 to a step of 8-bit video, so that the CPU and the GPU take the same
  directions. In all formats but floats the check is in whole numbers too, and both give the same.
- The original checks a row with the one above it after its own check, so from the top to the
  bottom. Here all rows are checked at once, eight times.
- At the edges the last sample repeats, where the original mirrors the picture.
- Half samples (`hp`) and `mclip` are missing.

`enlarge` makes a picture 2, 4 or 8 times as wide and as high, or one of both, with `sangnom`, `nnedi3` or
`eedi2`, as `edi_rpow2` and `nnedi3_resample` do for VapourSynth. No code of theirs is in it. Doubling
alone moves the picture by half a new sample, so at the end Spline36 moves it back. Each
plane goes back to its own place, for which frames in 4:2:0 have to state their chroma
location. Tests hold the samples of an even slope to their places, away from the edges and for
all six locations. In floats `sangnom` can take other directions on the GPU than on the CPU
from 4 times on: tiny differences of the first doubling can decide in the next one.
Differences from `nnedi3_resample`:

- It only enlarges. For another size, or another format, use `resize` or `convert` after it.
  That scales twice where the original scales once, which is a little softer.
- It works in the clip's own format, and not always in 16 bits. In 8 bits each step rounds,
  so convert to 16 bits first.
- It has no `sigmoid` and no conversion to linear light.

For all:

- The field order comes from the frames or from `rows`, as in `bwdif`, and progressive
  frames are not deinterlaced. Interlaced frames cannot be doubled: use `separate_fields`
  first.
- Doubling on its own moves the picture up or down by a quarter of one of the clip's rows, as
  in the originals, or left or right by a quarter of a column. In 4:2:0 that also moves the colours a little against the luma, as planes are
  doubled one by one.

`sangnom` uses 64 bytes of the GPU's memory for each sample that it makes, and `eedi2` 40, or
72 with `checks_corners`. `eedi3` uses about 210 by default, and more the larger `most_reach` is. With a window
of 48 by 6, `nnedi3` takes 3 to 4 times as long on the Radeon as with 32 by 6: such a
window no longer fits the registers. With both networks, 256 neurons and no prescreener
that is 2.3 s per 1080p frame. A much slower GPU could then need so long for one plane that
the system resets it.

`eedi3` with default settings takes 15 ms for each 1080p frame made from a field on a Radeon
RX 6800 XT, and 34 ms on an Arc A750, which took 51 before 2027-01-02. The Radeon was measured before. `nnedi3` as its guide, set as for
QTGMC, adds its own time: 27 and 106 ms in all.

## The motion plugin

`plugins/motion` does what `Analyse`, `Degrain1` to `Degrain6`, `Compensate` and more of MVTools do.
Its search is its own (decision 0020), and the filters after it follow vapoursynth-mvtools
(GPL-2.0-or-later). `find_motion` gives the motion to and from up to six frames around each one,
`degrain` removes noise with it, `degrain_from` does so with the frames around from another clip,
and `compensate` shows another frame with each block moved to its place. `Super` has no counterpart,
as everything needed is made on the way.

On 2026-12-30 this was measured on ten pieces of real and animated films in 1080p, 8 bits and
4:2:0, from the [collection of Xiph](https://media.xiph.org/video/derf/): `crowd_run`,
`old_town_cross`, `park_joy`, `pedestrian_area`, `rush_hour`, `sintel_trailer` (two scenes),
`sunflower`, `touchdown_pass` and `tractor`. Noise was added, and four frames of each were
compared with those without it. Both had their default thresholds, vectors in half samples,
and blocks of 8 samples that share 4. These are the means:

| Measure | Noisy | `Degrain1` | `degrain` | `Degrain3` | `degrain`, 3 frames |
|---|---|---|---|---|---|
| SSIMULACRA2 (more is better) | 58.9 | 69.7 | 70.6 | 73.8 | 74.0 |
| Butteraugli, 3-norm (less is better) | 2.06 | 1.53 | 1.44 | 1.28 | 1.24 |
| XPSNR in dB (more is better) | 35.6 | 38.5 | 39.2 | 40.4 | 41.2 |
| PSNR of the brightness in dB | 36.1 | 38.7 | 39.4 | 40.4 | 41.1 |

SSIMULACRA2 and Butteraugli are those of libjxl 0.13, and XPSNR that of FFmpeg, with the
brightness counting six times as much as each colour plane.

Differences from the original:

- Blocks share 4 samples by default, where `overlap` is 0.
- Motion is looked for by brightness alone. How much the colours differ is added at the end, so
  that a block found in something of another colour counts less. The original looks at them all
  the time by default, for which `chroma=False` switches that off.
- Thresholds are sums over 64 samples in steps of 8-bit video, for all block sizes and
  formats. For blocks with colours, that is the mean over the samples of all planes times 64.
- `smoothness` takes the place of `truemotion`, `lambda`, `lsad`, `pnew`, `pzero` and
  `pglobal`. There is no choice of search patterns, and no `dct`.
- Blocks reach beyond the picture so that they cover all of it. The original leaves up to one
  block at the right and the bottom as it is.
- Samples between others are on a cubic curve (Catmull-Rom), for the colours too, whose
  vectors the original rounds.
- Weights are floats, and rounding happens once, at the end.
- It also takes floats. `degrain` and `compensate` take RGB if the motion was found in another
  clip.
- Blocks are square, and at most 32 samples wide.
- There is one limit for all planes, and no `limitc`. What counts as another scene is a setting
  of the search. No motion is looked for between fields.
- `shares` sets how much blocks count by how many frames away they are, for which the original
  has no setting. vs-jetpack expects a build that has one, `weights`.
- `compensate` always moves blocks all the way, and has no `time`. To move the frames of another clip,
  as with a `Super` of it, call it on that one: `motion` only has to be of a clip with the same size
  and length. Blocks that differ too much are then that clip's own.
- Soft patterns that repeat, such as waves, can mislead the search more than the original's: it can
  take the next crest for the same one. Blocks of 16 or 32 help. To try the movement that most of the
  frame has, as the original does, changed nothing (2026-12-31).
- `Flow` is missing, and so is `Finest`, which writes down the enlarged picture that the original
  searches in. There is none here.

`refine_motion` looks again for motion that is known already, as `Recalculate` does, but in its
own way. The known vectors take the place of what the search finds in smaller pictures. Each
block starts from the nearest one, where the original goes between four by default. All blocks
are searched again. The original does that only for those that differ by more than `thsad`.

It gained next to nothing by itself. For the clips above, `degrain` with one frame gave these
means of SSIMULACRA2. The strong noise had 12 steps in the brightness and 7 in the colours, with a
`most_difference` of 1200 and a `scene_difference` of 2000:

| Blocks | Noise as above | Strong noise |
|---|---|---|
| 8 | 70.6 | 21.6 |
| 16 | 70.7 | 24.8 |
| 16, refined to 8 | 70.6 | 22.7 |
| 8, refined to 4 | 69.2 | 15.7 |
| `Degrain1`, 16 | 69.5 | - |
| `Degrain1`, 16, `Recalculate` to 8 | 69.6 | - |

So for strong noise, blocks of 16 do more than refining. `interpolate` and `motion_blur` came
out a little worse by most measures with 16 refined to 8 than with 8. It is of use for scripts
that need it, or to follow motion that was found in another clip, such as a blurred one.

`interpolate` changes the frame rate, as `FlowFPS` and `BlockFPS` do, and makes the frames in
between. Its way is its own. Each block of the new frame tries the vectors of blocks around it,
of both old frames, and takes the one along which both are most alike. Then blocks try the
vectors of their neighbours, a few times over, and prefer one that those have too. In the end
both frames are mixed, the nearer one more. So there are no holes where things move apart.

Every second frame was taken out of the clips above, and then made again. This is how near
those came to the real frames, for blocks of 8 that share 4:

| Measure | `FlowFPS` | `BlockFPS` | `interpolate` |
|---|---|---|---|
| SSIMULACRA2 (more is better) | 2.2 | 1.3 | 3.8 |
| Butteraugli, 3-norm (less is better) | 13.6 | 13.8 | 13.9 |
| XPSNR in dB (more is better) | 35.8 | 35.8 | 36.6 |
| PSNR of the brightness in dB | 32.3 | 32.2 | 32.9 |

These numbers are low for all of them, as the clips have much motion and only 12 to 25 frames
per second were left. It depends on the clip: `interpolate` is ahead where the camera moves
past many details (`park_joy`, `tractor`, `old_town_cross`), and the original where blurred
things move fast in front (`pedestrian_area`, `rush_hour`), and in `sunflower`.

Differences from the original:

- What only one of both frames shows is still mixed from both, so there are wrong pieces around
  things that move fast, and at the edges when the camera pans. The original has masks for
  that.
- Between scenes the nearer frame is shown. The original mixes both by default, for which
  `blend=False` shows the earlier one.
- The number of frames is rounded up: three frames become six at twice the rate. `FlowFPS`
  rounds down, and `BlockFPS` makes five.
- RGB is refused.
- At another scene, the frame states the HDR metadata of the earlier one, even if it shows the
  later one.
- There a float of the frame that is not shown can reach the new one on the GPU, if
  it is infinite, no number, or far beyond white.
- There are no modes, and no `ml`.

`rebuild_frames` makes listed frames anew from the nearest others, such as damaged ones or those
that show the frame before again. Scripts do that with `FlowInter`, which makes a frame between
any two. The listed frames are never read,
unless `reason` says that they are only repeated. Vectors are chosen as for `interpolate`. For ten real
clips, frames were made again and compared with the true ones. These are the means for four
frames of each, with blocks of 8 and of 16. "Repeated" shows the last good frame instead:

| One frame | Repeated | `FlowInter`, 8 | `FlowInter`, 16 | `rebuild_frames`, 8 | `rebuild_frames`, 16 |
|---|---|---|---|---|---|
| SSIMULACRA2, more is better | -71.5 | 2.2 | -1.2 | 3.8 | 2.4 |
| Butteraugli, less is better | 24.2 | 13.6 | 14.4 | 13.9 | 14.1 |
| XPSNR, more is better | 30.3 | 35.8 | 35.6 | 36.6 | 36.6 |
| PSNR, more is better | 25.1 | 32.3 | 32.0 | 32.9 | 32.9 |

| Middle of three in a row | Repeated | `FlowInter`, 8 | `FlowInter`, 16 | `rebuild_frames`, 8 | `rebuild_frames`, 16 |
|---|---|---|---|---|---|
| SSIMULACRA2, more is better | -188.6 | -31.1 | -31.4 | -27.6 | -22.8 |
| Butteraugli, less is better | 33.5 | 18.7 | 18.2 | 20.4 | 18.2 |
| XPSNR, more is better | 27.4 | 32.9 | 32.9 | 33.6 | 33.6 |
| PSNR, more is better | 22.4 | 28.9 | 28.8 | 29.2 | 29.3 |

For one frame, Butteraugli prefers `FlowInter` with blocks of 8. For frames in a row, blocks of
16 are the better choice by most measures. The differences from the original are those of
`interpolate`. There is no `ml` and no `blend` either.

`motion_blur` blurs things along their motion, as `FlowBlur` does. Every sample becomes the mean
of what passes it while the shutter is open. `shutter` is a share of the time from one frame to
the next, so 1 is `blur=100`, and `step` takes the place of `prec`.

For numbers, three of every four frames were taken out of the clips above, and those left were
blurred with a shutter that is always open. This is how near they came to the mean of the real
frames around them:

| Measure | Not blurred | `FlowBlur` | `motion_blur` |
|---|---|---|---|
| SSIMULACRA2 (more is better) | -24.7 | -6.7 | 10.3 |
| Butteraugli, 3-norm (less is better) | 16.9 | 11.9 | 9.8 |
| XPSNR in dB (more is better) | 32.7 | 35.6 | 37.9 |
| PSNR of the brightness in dB | 29.6 | 33.4 | 35.5 |

Again the numbers are low because so much time is between those frames. Both used blocks of 8
that share 4. `motion_blur` is ahead in each of the clips by each measure, but for Butteraugli
in `old_town_cross`. The same clips also helped to choose between ways of doing it.

Differences from the original:

- Vectors are chosen as for `interpolate`, for the middle of the time that the shutter is open
  before the frame, and for that after it. The original takes those of the frames before and
  after as they are.
- The time before the frame and that after it count the same. In the original, a sample that
  something passes only in one of them gets too much of that.
- `step` is the most that reads are apart. The original rounds their number down, so they can be
  almost twice as far apart, and colours can stay sharp where the brightness is blurred. At most
  64 samples are read each way.
- Samples between others are on a straight line from one to the next.
- RGB is refused.
- A float that is no number, infinite or far beyond white spreads along the way. Next to an
  infinite one, the CPU and the GPU can differ.

`motion_mask` shows the motion as a grey picture in the format of the clip. In between the
middles of blocks it changes evenly. It does what `Mask` and `SCDetection` do:

| `MotionMaskKind` | Original | What gives white by default there |
|---|---|---|
| `Length` | `kind=0` | 100 samples |
| `Difference` | `kind=1` | 1600 over 64 samples, so 16 times `ml`, without colours |
| `Covered` | `kind=2` | 1.25 of the way between blocks, so `ml` / 80 |
| `OtherScene` | `SCDetection` | another scene |

Differences from the original:

- The kinds 3 to 5, which show the vectors themselves, are missing. So is `time`.
- `Difference` is the mean over the samples of all planes. The original adds those of the
  colours, but divides by the number of the first plane alone. So 4:2:0 needs 1067 for the same,
  4:2:2 800 and 4:4:4 533.
- `Covered` shows the blocks on both sides of a place where things come together. Which ones
  the original shows depends on how far they move, and on whether its vectors are backward.
- `SCDetection` writes frame properties, for which there are no fields here. So `OtherScene`
  makes a mask: white if the frame at `offset` is of another scene.
- It takes all sample formats. The original repeats its last column and row where it has no
  blocks.

`find_camera` finds how the camera moves, and `compensate_camera` shows another frame as the
camera sees it now. They do what `DepanAnalyse`, `DepanEstimate` and `DepanCompensate` of MVTools
do, but in an own way, and give other results: the licence of those is not clear enough to follow
their code. `find_camera` works in two steps:

1. Of the movements that two blocks give, it takes the one that most blocks agree with (random
   sample consensus). Things that move otherwise are left out, if they are not most of the
   picture. Flat areas have no say, as they look alike wherever the camera moves.
2. It moves the picture that way and corrects the movement by what is still different, twice (the
   method of Lucas and Kanade). Vectors alone are a quarter of a sample off if all blocks round the
   same way, which would be seen as trembling.

- A movement is a shift, a turn and a change of size. `CameraMoves::Shift` allows the shift alone.
- If fewer than `share` of the blocks that are not flat agree, the movement is unknown. Then `compensate_camera`
  shows the current frame. So it does at another scene, and before the first and after the last
  frame.
- Samples in between come from a cubic (Catmull and Rom), and beyond the edges the last sample
  repeats, or the current frame is shown. The original shows black there, or mirrors the picture.
- The camera's perspective and the different movement of near and far things are not followed.
- If a large thing moves by less than two samples otherwise than the camera, the two can be taken
  for one turn or change of size. `CameraMoves::Shift` avoids that.
- With strong noise or fades, the search takes every frame for another scene. Then raise its
  `scene_difference`, or set `scene_share` to 1.
- Both fits run on the CPU, as they work with vectors and sums, and not with samples.

`steady_camera` takes away the shaking of the camera. It stands in for `Stab` of soifunc and
`DepanStabilise` of MVTools, in an own way. It adds up the movements that `find_camera` found from
frame to frame, over `frames` of them before and after each frame, and lays a straight line through
the positions. Each frame is moved to where the line has it.

- So an even shift of the camera stays, also at the ends of a scene. Even zooms and turns stay
  nearly the same with the default of 7 `frames`. With 60 they are changed: a zoom of half a percent
  per frame by up to 17 samples at 1080p.
- Each frame is moved once and never mixed with others. Moving by parts of a sample softens it a
  little.
- A place is moved by at most `most_shift` samples. Beyond that a part of the shaking stays, so that no
  frame is left behind.
- A movement that suddenly differs from the others by more than 16 samples, and more than `most_shift`,
  ends the path as another scene does. That is so if a fast pan starts or if a large thing passes.
  If something slower fills most of the picture, `steady_camera` follows it. Then raise the `share` of
  `find_camera`, or lower `most_shift`.
- Scenes of two frames are not steadied, and at the ends of longer ones more of the shaking stays.
- Frames count and not their times, so clips should have an even frame rate.
- The picture is not enlarged to hide its edges, and they are not filled from other frames.
- Each frame is needed again `frames` frames after it was searched. For more than about 30 at 4K,
  raise the memory budgets, or the source has to make frames twice.
- `Stab` compares each frame with a mean of 15 instead. That was tried, and took the wrong shift
  for some frames that shook by 4 samples.

A single frame of real 1080p clips was shaken by up to 4 whole samples to each side. This is how
much each frame then differs from the next on average, in steps of 8-bit video:

| Clip | Shaken | `steady_camera` |
|---|---|---|
| `park_joy` | 24.7 | 2.6 |
| `old_town_cross` | 13.1 | 1.2 |
| `rush_hour` | 7.4 | 0.4 |

With the search it takes about 6 ms per 1080p frame on a Radeon RX 6800 XT, and 11 to 17 ms on an
Arc A750.

## Noise filters on real clips

On 2026-12-30 all of these ran over the ten clips named under the motion plugin, with noise of
4 steps of 8-bit video in the brightness and 2.5 in the colours. These are the means over four
frames of each. `degrain` had its default strength, and `nl_means` twice the noise. The others
got the noise itself, as far as they have a setting for it.

| Filter | SSIMULACRA2 | Butteraugli | XPSNR | PSNR |
|---|---|---|---|---|
| `dfttest`, twice the noise's power | 74.2 | 1.11 | 42.5 | 42.0 |
| `degrain`, 3 frames | 74.0 | 1.24 | 41.2 | 41.1 |
| `dfttest` | 72.4 | 1.29 | 40.5 | 40.5 |
| `wnnm`, `frames` 1, 1.9 times the noise | 72.3 | 1.20 | 41.3 | 41.3 |
| `bm3d`, `frames` 1, twice | 71.5 | 1.30 | 40.9 | 40.6 |
| `wnnm`, 1.9 times the noise | 71.1 | 1.24 | 41.2 | 41.0 |
| `nl_means` | 71.1 | 1.24 | 42.0 | 41.0 |
| `degrain`, 1 frame | 70.6 | 1.44 | 39.2 | 39.4 |
| `bm3d` | 70.3 | 1.31 | 40.6 | 40.4 |
| `bilateral`, 1.5 and 12 | 65.5 | 1.33 | 40.9 | 40.2 |
| `flux_smooth`, 7 and 7 | 64.8 | 1.70 | 37.9 | 37.7 |
| `wnnm` | 62.1 | 1.88 | 36.5 | 36.9 |
| `temporal_smooth` | 59.4 | 2.05 | 35.8 | 36.1 |
| none | 58.9 | 2.06 | 35.6 | 36.1 |
| `median`, 1 | 51.6 | 2.13 | 38.0 | 36.9 |
| `temporal_median`, 1 | -3.1 | 11.6 | 33.5 | 31.7 |

`temporal_median` has nothing against motion, so it only suits still pictures. The clips have
even noise, which is kind to `dfttest` and `bm3d`. Film grain is not like that.

The original DFTTest and BM3DCPU ran over the same frames. With `dfttest`, one sample in
100000 differs, by one step. With `bm3d` 2.6 % do, almost all by one step, and the measures are
the same.

### Along the motion

`filter_along_motion` gives a noise filter the frames around each one with everything moved to where
it is now. On 2026-12-31 it ran over the same clips, for all rows with "along motion". The motion was
searched with blocks of 16, and refined with blocks of 8:

| Filter | SSIMULACRA2 | Butteraugli | XPSNR | PSNR |
|---|---|---|---|---|
| `dfttest`, twice the noise's power, 2 frames, along motion | 76.0 | 1.05 | 43.2 | 42.4 |
| the same without motion | 74.2 | 1.12 | 42.6 | 41.9 |
| `bm3d`, `frames` 1, `guide` from `degrain` | 75.0 | 1.16 | 41.6 | 41.4 |
| the same with `guide` from `bm3d` | 71.5 | 1.30 | 40.9 | 40.6 |
| `dfttest`, along motion | 74.9 | 1.12 | 42.3 | 42.1 |
| the same without motion | 72.4 | 1.29 | 40.5 | 40.5 |
| `nl_means`, along motion | 72.2 | 1.20 | 42.5 | 41.7 |
| the same without motion | 71.1 | 1.24 | 42.0 | 41.0 |
| `flux_smooth`, along motion | 67.5 | 1.56 | 38.6 | 38.4 |
| the same without motion | 64.8 | 1.70 | 37.9 | 37.7 |
| `temporal_smooth`, along motion | 59.9 | 2.03 | 35.9 | 36.2 |
| the same without motion | 59.4 | 2.05 | 35.8 | 36.1 |

For all but `dfttest` with 1 frame and `bm3d`, the motion was searched in a clip that `dfttest` had
cleaned. For `degrain` itself that was worse than searching in the noisy clip.

`bm3d` needs no `filter_along_motion`: `guide` takes a clip that `degrain` made, as `hqbm3d` of
soifunc does. `mc_dfttest` of soifunc is `degrain` with motion from a clip that `dfttest` cleaned.
Its `magic_denoise` is missing.

`degrain_from` takes the frames around from another clip, as `Degrain` does with a `Super` of
another clip. That allows what is known as MCDegrainSharp, an idea of Didée: sharpen the frames
around and blur the frame itself a little, so that things get sharper where they can be followed,
and softer where not. On the clips above that gained nothing over `degrain`, so there is no filter
for it:

| Filter, 3 frames | SSIMULACRA2 | Butteraugli | XPSNR | PSNR |
|---|---|---|---|---|
| `degrain` | 74.0 | 1.24 | 41.2 | 41.1 |
| `degrain`, and sharpened by 0.2 after it | 73.6 | 1.28 | 40.9 | 40.6 |
| `degrain_from`, itself blurred by 0.3, and those around sharpened by 0.3 | 73.6 | 1.24 | 41.2 | 41.1 |
| `degrain_from`, itself blurred by 0.3, and those around sharpened by 0.6 | 73.2 | 1.29 | 41.0 | 40.8 |

Here sharpening by 0.3 adds 0.3 times the difference to a `Blur::Binomial(1)`, and blurring takes it
away. These measures compare with the clip before the noise, so they do not favour a picture that is
sharper than that.

### Enlarging real clips

On 2026-12-31, eight of the clips were made half as wide and high in three ways, and then enlarged
again to 1080p. The means over all:

| Enlarged with | SSIMULACRA2 | Butteraugli | XPSNR | PSNR |
|---|---|---|---|---|
| `resize` with Lanczos, 3 taps | 74.6 | 1.47 | 40.8 | 38.3 |
| `resize` with Spline36 | 73.9 | 1.50 | 40.7 | 38.2 |
| `enlarge` with `nnedi3` as in `good_resize` | 72.8 | 1.68 | 40.6 | 38.1 |
| `enlarge` with its default settings | 72.3 | 1.72 | 40.5 | 38.0 |

So `nnedi3` is no gain for footage from a camera. It is made for clean slanted lines, where a kernel
leaves steps.

### Sharpening afterwards

`contrasharpen` makes a cleaned clip look sharper, but seldom brings it closer to the clean one. On
2026-12-31 it ran with `radius` 1 after three filters on eight of the clips, all but the two that
are animated:

| Filter | SSIMULACRA2 | Butteraugli | XPSNR | PSNR |
|---|---|---|---|---|
| `dfttest`, twice the noise's power, 2 frames, along motion | 74.9 | 1.11 | 42.9 | 41.3 |
| then `contrasharpen` | 74.6 | 1.20 | 42.6 | 40.8 |
| `degrain`, 3 frames, `most_difference` 400 | 72.8 | 1.30 | 41.9 | 40.4 |
| then `contrasharpen` | 72.1 | 1.38 | 41.4 | 39.8 |
| `flux_smooth`, along motion | 68.2 | 1.54 | 39.8 | 38.2 |
| then `contrasharpen` | 66.0 | 1.68 | 39.3 | 37.5 |
| `degrain`, 3 frames, `most_difference` 800, which is too much | 66.7 | 1.85 | 41.5 | 39.8 |
| then `contrasharpen` | 67.5 | 1.88 | 41.3 | 39.6 |

So it suits clips that were cleaned too much. By the first two measures, `radius` 2 was worse than 1.

## The frequency plugin

`plugins/frequency` has `dfttest`, `bm3d`, `wnnm`, `dct_filter` and `compress_blocks`.

`dfttest` is after VapourSynth-DFTTest (GPL-3.0-or-later). Tests
hold it to numbers of the original's own C++ code, on the CPU and on the GPU, for 30
changes of settings. The names of its `ftype` are, in order, `Wiener`, `Threshold`,
`Multiply`, `MultiplyRange` and `Enhance`. Differences on purpose:

- Only overlapping blocks (`smode` 1) are there. Taking one sample of each block is much
  slower and rarely used.
- `nlocation`, which learns the noise from places in the video, is missing.
- `tbsize` can be 13 at most and not 15, because a shader can read 14 pictures. A block
  has from 2 to 64 rows, and at most 16 cover a place in a row.
- With overlaps of less than half a block, the original can leave a few columns and rows
  at the right and bottom without all their blocks. Here they have them.
- Interlaced frames are refused. So is `FlatTop` without overlaps for a few block sizes:
  its weights add up to 0 there, which made the original divide by 0.
- A float sample that is no number, infinite or huge can spoil the blocks next to its own
  ones too, and not the same ones on the CPU and on the GPU. Two blocks share a transform.

On the GPU it needs 16 bytes per sample of the largest plane in one piece, as `convert`
does. In all it is about 72 for each sample of a plane, and 32 more for every frame
before and after beyond the first. Planes of the same size share that, and frames made at
the same time do too.

Large overlaps cost most: 12 of 16 takes four times the work of 8 of 16. The largest
blocks with the largest overlaps and six frames take minutes per frame on the CPU.

| 1080p, 8-bit 4:2:0, ms per frame | CPU | GPU |
|---|---|---|
| no filter | 3.1 | 3.1 |
| `dfttest` | 58 | 14.1 |
| `dfttest`, `overlap` 8 | 16.1 | 4.2 |
| `dct_filter` | 3.0 | 2.8 |
| `bm3d` | 21 | 8.3 |
| `bm3d`, `block_step` 4 | 74 | 27 |
| `bm3d`, `frames` 1 | 44 | 19 |
| `bm3d` twice, the second time with `guide` | 44 | 16 |

`bm3d` is after BM3DCPU of VapourSynth-BM3DCUDA (GPL-2.0-or-later). Tests hold it to
numbers of the original's own C++ code, on the CPU and on the GPU, for nine sets of
settings, each with and without `guide`. In that code one thing was changed: it divides
exactly, where the processor's fast division is off by up to 1/2700. The original's names
for `guide`, `radius`, `frames`, `followed`, `followed_radius` and `shares_places` are `ref`,
`bm_range`, `radius`, `ps_num`, `ps_range` and `chroma`.
Differences on purpose:

- Several frames needed a second filter, `VAggregate`. Here one call does all.
- It takes whole numbers as well as floats, and `sigma` is always in steps of 8-bit video.
  The original left the conversion to others, so limited range became full range first. For
  the same result there, multiply `sigma` by 219/255 for luma and 224/255 for chroma.
- Blocks are compared in whole quarters of a step, and two samples count as 128 steps apart
  at most. So the CPU and the GPU always find the same blocks. In floats, rounding would
  pick one of two equally good ones.
- `shares_places` works for RGB too. Noise is best removed in YUV or another format with
  one plane for brightness, as the places come from the first plane.
- `radius` is 16 at most, `frames` 4 and `followed_radius` 8. All settings but `sigma` are the same
  for all planes.
- Frames around the current one that are interlaced or state other colours are left out.
- `frames` 4 works up to 3640 rows. 8K video can have 3.
- Planes smaller than 8x8 and interlaced frames are refused.

Without `guide`, a frequency right at the limit can be kept on the CPU and removed on the
GPU. That is rare, and changes samples of that group by a quarter of `sigma` at most. A float sample that is no number or
infinite spoils all blocks of its groups.

`wnnm` is after VapourSynth-WNNM (MIT) and its port in vszip. It finds alike blocks as `bm3d` does.
Then it keeps what is strong in several of them at once, and removes the rest. Tests hold it to
numbers of that port for 14 sets of settings, on the CPU and on the GPU.

- `sigma` does little if it is the strength of the noise, as in the original. About twice that
  cleans best: see the table of noise filters. From 2.2 times on, details suffer more.
- `guide` only helps to find alike blocks, so running it twice gains little. `block_step` 4 gains more.
- `keeps_mean` is `residual`, `weighs_groups` is `adaptive_aggregation`, and `guide` is `rclip`. The
  other names are those of `bm3d`. Blocks always have 8x8 samples and groups 8 blocks, the
  defaults of the original.
- The original takes floats only. In whole numbers U and V have 128 steps added. Those are taken
  off first, so colours come out as in floats.
- `radius` 1 is refused. A group at the edge would not find 8 blocks, and then the original takes
  fewer. In planes of less than 10 rows or columns that can still be so. There the block itself
  fills the group, so the result differs from the original's.
- As in the original, up to 8 blocks of each frame can get into a group, and none twice. In
  `bm3d` it is `followed`, and one can get in twice.
- All other differences on purpose are those of `bm3d`.

| 1080p, 8-bit 4:2:0, ms per frame | Radeon RX 6800 XT | Arc A750 |
|---|---|---|
| no filter | 1.2 | 2.4 |
| `bm3d` | 7.7 | 14.2 |
| `wnnm` | 7.4 | 15.2 |
| `wnnm`, `frames` 1 | 14.0 | 22.8 |
| `wnnm`, `block_step` 4 | 21.2 | 30.9 |

These clips were made and not decoded, so the numbers are lower than those above.

On the GPU `bm3d` and `wnnm` need about this many bytes for each sample of the clip. Planes that
are not filtered count too:

| `frames` | 0 | 1 | 2 | 4 |
|---|---|---|---|---|
| in all | 140 | 310 | 530 | 1140 |
| in one piece, for each sample of the largest plane | 24 | 48 | 80 | 144 |

With `guide` it is 64 more in all. A `radius` of 16 takes 74 in one piece, and large
`followed` and `followed_radius` up to 170. Some GPUs allow only 128 MiB in one piece, which
is too little for 4K. Such a frame is an error. On both the GPU and the CPU, 648 of the
1140 bytes for 4 frames are results that several frames share, so 4K with that setting needs
8 GB for these alone.

The best settings, `block_step` 1 with the largest others, take most of a minute for each 1080p
plane on the CPU.

`dct_filter` is after VapourSynth-DCTFilter (MIT). It multiplies the frequencies of
blocks of 8x8 samples by eight factors, and tests hold it to numbers of the original's
own C++ code too. Interlaced frames are refused. A float sample that is no
number or infinite spoils its whole block, as in the original.

`compress_blocks` does the damage of MPEG-2 or JPEG, to test filters that remove it. It is after
`Compress` of vszip (MIT), which follows FFmpeg (LGPL-2.1-or-later). Tests hold it to the pictures of
vszip 25 (2026-12-31), with four settings of each codec. All samples are equal, on the CPU and on the
GPU, as both calculate in whole numbers. Differences:

- Formats other than 8 bits are rounded to 8 bits first, and the result has steps of 8 bits. The
  original takes 8 bits only. So white of full range is 1020 in 10 bits.
- In floats that first step can fall to the other side on a GPU for numbers right between two steps.
  A sample that is no number is taken for 0 of 8 bits.
- `dc_prec` from 0 to 3 is `mean_bits` from 8 to 11, and `chroma` is `planes`.
- Interlaced frames are refused.
- Only single pictures are compressed. What codecs do between frames is missing, as in the original.

FFT3DFilter is not ported. Its licence is version 2 of the GPL alone, which does not go
together with version 3. `dfttest` does the same kind of work.

## Non-local means

`plugins/nl-means` has `nl_means`, which can also compare patches in another clip, its `guide`.
It was written from the paper. Tests hold it to vszip's `NLMeans`, which is after KNLMeansCL, in
floats to a thousandth of a step of 8-bit video. Their settings in ours:

| `NLMeans` | Here |
|---|---|
| `h` | `strength`, and `chroma_strength` for U and V |
| `d`, `a`, `s` | `frames`, `search_radius`, `patch_radius` |
| `rclip` | `guide` |
| `wmode` 0, their default | `NlMeansWeighting::Gaussian` |
| `wmode` 2 | `NlMeansWeighting::Compact`, our default |

Differences on purpose:

- By default `patch_radius` is 3, where `s` is 4, and `strength` is 4, where `h` is 1.2.
- `wmode` 1 and 3 and `wref` are missing. `frames` goes up to 8 and `search_radius` up to 16.
- Each plane is compared on its own. `channels` can also compare several together.
- At the edges of the picture the last samples repeat. The original has black there.

## The quality plugin

`plugins/quality` measures how much each frame differs from that of another clip, as eyes
would judge it. The result is a clip with one float sample for each frame, and for the last three
one in each plane:

| Filter | After | The same picture | Hardly visible | Worse |
|---|---|---|---|---|
| `ssimulacra2` | ssimulacra2 2.1 by Cloudinary | 100 | about 90 | less, also below 0 |
| `butteraugli` | Butteraugli of libjxl 0.13 | 0 | below 1 | more |
| `xpsnr` | FFmpeg's xpsnr (LGPL-2.1-or-later) | infinite | - | less |
| `ssim` | the paper by Wang and others, 2004 | 1 | - | less |
| `gmsd` | the paper by Xue and others, 2014 | 0 | - | more |

Read the numbers of U and V from the frames' planes. The filter `plane` makes a picture of them,
for which it adds 128/255.

`butteraugli` can also give the largest difference of a frame, or all of them as a picture.

The first two want RGB in floats and linear light, which `convert` makes. `xpsnr` wants YUV or grey
in whole numbers. `ssim` and `gmsd` take every format, and compare samples as they are stored.

`xpsnr` is the PSNR in dB, but errors weigh less where the original has many details or moves. So it
matters which clip is the original: `clip.xpsnr(original)`. In FFmpeg the original is the first
input, and with both the wrong way round the result differs by some dB.

Frames of six real 1080p clips, damaged in different ways, got these scores:

| Frame | 1 | 2 | 3 | 4 | 5 | 6 |
|---|---|---|---|---|---|---|
| ssimulacra2, original | 17.418 | 74.135 | 52.357 | 67.892 | -9.419 | 74.961 |
| `ssimulacra2` | 17.422 | 74.229 | 52.383 | 67.983 | -9.417 | 74.994 |
| Butteraugli, original | 8.85575 | 1.20709 | 3.39066 | 1.37747 | 19.96109 | 1.10900 |
| `butteraugli` | 8.85575 | 1.20709 | 3.39066 | 1.37747 | 19.96110 | 1.10900 |

The original of SSIMULACRA2 loses digits where both pictures are nearly the same. Calculated
with 64 bits, frames 2 and 4 get 74.229 and 67.983.

For noise on three of the clips, `xpsnr` gave the means that FFmpeg 8.1 prints, in all four digits
after the point. For the mean of a clip, FFmpeg does not add up dB, but the numbers
`10^(-dB / 20)`.

`ssim` and `gmsd` were written from the formulas of their papers. Tests hold them on the CPU to
these formulas, worked out in the plainest way, to 0.000002, and the GPU to the CPU, to 0.000005.
What the papers leave open, or what other programs do otherwise:

- `ssim` takes only windows that lie inside the picture. It does not shrink pictures first. [The
  page of the authors](https://ece.uwaterloo.ca/~z70wang/research/ssim/) advises to do so for large
  ones: with F as the height or width through 256, rounded, take the mean of each F by F samples.
  For that, resize both clips before.
- FFmpeg's `ssim` uses square windows of 8 by 8 samples, so its numbers are others.
- `gmsd` halves both pictures first, as in the paper. At the edges the last sample repeats.
- `gmsd` says how unevenly damage is spread. A change that is the same everywhere hardly counts.

| 1080p, 8-bit 4:2:0, ms per frame | Radeon RX 6800 XT | Arc A750 |
|---|---|---|
| no filter | 1.2 | 2.8 |
| `xpsnr` | 1.3 | 3.6 |
| `ssim` | 1.9 | 5.7 |
| `gmsd` | 1.9 | 4.0 |

Differences from the originals:

- `xpsnr` takes samples of 16 bits as they are. FFmpeg takes those from 32768 on for negative ones.
- `xpsnr` takes the frame rate from the original, and FFmpeg from the other clip.
- In pictures larger than 2048x1152 with an odd width, `xpsnr` differs by up to about 0.03 dB. FFmpeg
  reads one sample beyond the edge there. With an odd height it crashes.
- Pictures of less than about 2000 samples are too small for `xpsnr` to weigh, so they get the plain
  PSNR. FFmpeg 8.1 crashes on them.
- The programs of the first two read files and take pictures without a stated colour space as sRGB. Here the clip
  has to state its colours. Video in the curve of BT.709 is not sRGB, so its scores differ a little
  from those of frames that were saved as pictures first.
- `white_brightness` is `intensity_target` of Butteraugli, and 80 as in its program.
- Transparency is not looked at.
- Interlaced frames are refused. The first two refuse pictures with less than 8 rows or columns, and
  `ssim` planes with less than 11.
- Samples that are no number, infinite, or more than a million times as bright as white make the
  result of a frame NaN, or with `ssim` and `gmsd` that of the plane. `xpsnr` takes no floats.

A render that makes one 1080p frame after the other needs up to 700 MB on the GPU for
`ssimulacra2` and 800 MB for `butteraugli`. 4K takes four times that.

## The networks plugin

`plugins/networks` removes noise with neural networks, [doubles the
size](#doubling-the-size-with-artcnn) with them, [makes frames in
between](#new-frames-between-others-with-rife), and [runs others from
files](#running-any-network-from-a-file). You need a file with the trained numbers
of the network, its weights, which is not part of Revontulet (decision 0022). The authors offer
them at <https://github.com/cszn/KAIR/releases/tag/v1.0>. That project is under the MIT licence:

| Filter | After | For RGB | For grey clips | Size |
|---|---|---|---|---|
| `ffdnet` | FFDNet, vs-ffdnet (MIT) | `ffdnet_color.pth` | `ffdnet_gray.pth` | 3.4 and 1.9 MB |
| `dpir` | DPIR, vs-dpir (MIT) | `drunet_color.pth` | `drunet_gray.pth` | 131 MB |
| `dpir` with `DpirTask::Blocks` | the same | `drunet_deblocking_color.pth` | `drunet_deblocking_grayscale.pth` | 131 MB |

`NetworkWeights::open` runs nothing that is in such a file. One that asks for more than tables of 32-bit
floats and plain values is an error.

Both take floats in the curve that video has, not linear light. For video, `convert` to RGB in
floats first and back afterwards.

Three real 1080p frames, cut to 960x544, with even noise added, and the mean of what is left.
`bm3d` ran twice, with `guide`, `block_step` 4 and the right `sigma`:

| Noise | Measure | Noisy | `bm3d` | `ffdnet` | `dpir` |
|---|---|---|---|---|---|
| 5 | PSNR | 34.2 | 37.0 | 38.2 | 38.5 |
| 5 | SSIMULACRA2 | 74.9 | 78.0 | 79.5 | 80.1 |
| 5 | Butteraugli | 1.22 | 0.98 | 0.87 | 0.83 |
| 15 | PSNR | 24.7 | 30.0 | 32.1 | 32.5 |
| 15 | SSIMULACRA2 | 26.9 | 45.9 | 53.5 | 55.5 |
| 15 | Butteraugli | 3.47 | 2.23 | 1.84 | 1.77 |
| 30 | PSNR | 19.0 | 25.9 | 28.9 | 29.3 |
| 30 | SSIMULACRA2 | -23.6 | 8.2 | 23.6 | 27.8 |
| 30 | Butteraugli | 6.85 | 3.75 | 3.01 | 2.88 |

Even noise is what the networks were trained for. Film grain is not like that.

Seconds for a frame on the Arc A750, and the memory there with one frame after the other. The
CPU's time is worked out from a frame of 192x160 samples:

| | `ffdnet` | `dpir` |
|---|---|---|
| 1080p | 0.14 | 1.1 |
| 4K | 0.56 | 4.0 |
| memory for 1080p | 1.2 GB | 1.9 GB |
| 1080p on one thread of the CPU | about 65 | about 800 |

With the authors' weights, both give what a plain second implementation gives, to 0.0004 steps
of 8-bit video.

On a Radeon RX 6800 XT, a 1080p frame in colour took `ffdnet` 0.13 to 0.15 seconds, and `dpir`
1.3. That was before decision 0042, which made the Arc faster.

- FFDNet looks 24 or 30 samples far, and tiles overlap by that much, so they change nothing.
  DPIR looks at nearly the whole frame. Its tiles overlap by 64 samples, where vs-dpir takes 8 by
  default. That changes samples by 0.02 steps on average, and by up to 1.5. A 1080p frame has
  three tiles.
- 8K is too large for both, on the CPU too, and is an error when the clip is made. Only `ffdnet`
  for grey clips takes it.
- `strength` is one number for the whole frame. vs-dpir also takes a clip.
- Samples are held between 0 and 1 first, as vs-dpir does. vs-ffdnet does not.
- Interlaced frames and linear light are refused.

SCUNet, which is newer, runs from a file of ONNX: see `run_network` below.

### Doubling the size with ArtCNN

`artcnn` doubles the width and height of a grey clip in floats, after ArtCNN (MIT). Its author offers
the weights at <https://github.com/Artoriuz/ArtCNN>, as files that end in `.onnx`. `NetworkWeights::open`
takes only tables of 32-bit floats from them.

It is made for the brightness of video. This enlarges U and V of a YUV clip with a plain curve, and
the brightness with the network:

```rust
fn twice_as_large(clip: Clip, weights: &Weights) -> Result<Clip> {
    let (width, height) = (2 * clip.info().width, 2 * clip.info().height);
    let layout = clip.info().layout;
    let mut floats = Conversion::default();
    floats.sample = Some(SampleFormat::F32);
    let clip = clip.convert(&floats)?;
    let brightness = clip.clone().plane(0)?.artcnn(weights)?;
    let colours = clip.resize(width, height, ResizeKernel::bicubic(0.0, 0.5))?;
    let [u, v] = [colours.clone().plane(1)?, colours.plane(2)?];
    brightness.join_planes([u, v], layout)
}
```

The first frame of ten real 1080p clips, two of them computer animation, made half as large and
then doubled again. The mean for the brightness, and the seconds for a 1080p frame that
becomes a 4K one:

| | PSNR | SSIMULACRA2 | Butteraugli | Radeon | Arc |
|---|---|---|---|---|---|
| `resize` with Lanczos, 3 taps | 37.0 | 75.8 | 1.56 | | |
| `good_resize` with `nnedi3` | 37.2 | 75.5 | 1.64 | | |
| `C4F16` | 38.3 | 80.0 | 1.42 | 0.04 | 0.05 |
| `C4F32` | 38.5 | 80.4 | 1.38 | 0.08 | 0.11 |
| `R8F64` | 38.8 | 81.0 | 1.32 | 0.76 | 1.0 |
| `R16F96` | 38.8 | 81.1 | 1.30 | not measured | not measured |

`C4F32_DS` is for soft sources: it sharpens, so it is farther from the original here, with 37.4, 75.9
and 1.58.

With the author's weights, samples differ by less than 0.001 steps of 8-bit video from those of a
plain second implementation. The author's shaders for video players, run by libplacebo with
half-precision floats, differ from both by 0.11 to 0.13 steps on average.

- Tiles overlap by as much as the network looks around, so they change nothing.
- Files for U and V (`Chroma` in their names) and for JPEG pictures run with `run_network`. Here they
  are refused, as are all others with other steps.
- Interlaced frames and linear light are refused. Samples are held between 0 and 1, before and after.
- 8K can become 16K. Larger frames are an error when the clip is made.

### Running any network from a file

`run_network` runs a network from a file of ONNX. Such a file holds the steps of the network besides
its numbers, so nothing here has to know it:

```rust
fn twice_as_large(clip: Clip) -> Result<Clip> {
    let model = NetworkModel::open("noise1_scale2.0x_model.onnx")?;
    let mut floats = Conversion::default();
    floats.sample = Some(SampleFormat::F32);
    floats.layout = Some(PlaneLayout::Rgb);
    clip.convert(&floats)?.run_network(&model, &RunNetworkSettings::default())
}
```

A network that makes 2 planes of 3 gets YUV 4:4:4, and makes U and V anew by what Y shows. Y stays as
it is. The author of ArtCNN offers such files for video in 4:2:0, and says to enlarge U and V with a
bilinear curve before:

```rust
fn sharper_colours(clip: Clip) -> Result<Clip> {
    let model = NetworkModel::open("ArtCNN_R8F64_Chroma.onnx")?;
    let mut floats = Conversion::default();
    floats.sample = Some(SampleFormat::F32);
    floats.layout = Some(PlaneLayout::Yuv444);
    floats.chroma_kernel = ResizeKernel::Bilinear;
    clip.convert(&floats)?.run_network(&model, &RunNetworkSettings::default())
}
```

The first frame of the ten clips from above, in 960x540 so that their real U and V were as large as
Y, stored in 8-bit 4:2:0 and then enlarged again. The PSNR of U and V together:

| | Mean | Lowest | Highest |
|---|---|---|---|
| `convert` with a bilinear curve | 43.8 | 33.9 | 49.3 |
| `convert` with its usual curve, bicubic | 44.0 | 33.9 | 49.5 |
| `convert` with Lanczos | 44.9 | 34.5 | 50.4 |
| `ArtCNN_R8F64_Chroma` | 45.8 | 36.1 | 53.9 |

In one of the ten, Lanczos was 0.7 better than the network. It makes 1.2 frames of 1080p a second on
the Arc A750. Its samples differ from those of ONNX Runtime by less than 0.003 steps of 8-bit video.
So do those of `JPEG420`, which takes RGB, on a small picture.

These were tried, as the vs-mlrt project offers them at
<https://github.com/AmusementClub/vs-mlrt/releases>. 1080p frames in colour on the Arc A750, with
decoding, conversion and a lossless file as the result:

| Network | File | Makes | Frames a second | Memory on the card |
|---|---|---|---|---|
| AnimeJaNai, smallest | `animejanaiV3-HD-L1` | 4K | 10.4 | 3.0 GB |
| waifu2x | `upconv_7_anime_style_art_rgb` | 4K | 3.4 | 3.0 GB |
| Ani4K | `Ani4Kv2-G6i2-Compact` | 4K | 2.2 | 3.1 GB |
| Real-ESRGAN | `realesr-animevideov3` | 8K | 1.6 | 4.1 GB |
| Real-ESRGAN | `RealESRGANv2-animevideo-xsx2` | 4K | 2.1 | 2.2 GB |
| waifu2x | `cunet` | 4K | 1.2 | 5.7 GB |
| Real-CUGAN | `up2x-latest` | 4K | 1.2 | 5.9 GB |
| DPIR | `drunet_color` | 1080p | 0.8 | not measured |
| waifu2x | `swin_unet_art/scale2x` | 4K | 0.6 | 2.4 GB |
| SCUNet | `scunet_color_real_psnr` | 1080p | 0.5 | 2.5 GB |
| SwinIR, small | `002_lightweightSR_..._SwinIR-S_x2` | 4K | 0.3 | 2.1 GB |
| waifu2x | `swin_unet_art/scale4x` | 8K | 0.3 | 3.8 GB |

On a Radeon RX 6800 XT, measured before layers made samples in blocks (decision 0042): AnimeJaNai makes 9.6 frames a second,
`upconv_7` 2.9, Ani4K 1.9, Real-ESRGAN 1.7, `cunet` 1.0, Real-CUGAN 0.9 and DPIR 0.6.

All 71 networks for single frames in that collection give what ONNX Runtime gives, to 0.01 steps of
8-bit video on a small picture, and to 0.2 on real frames in tiles. The network of DPIR takes as long as with `dpir`.

So do 63 of its 64 networks with attention, on a picture of 192x128: SCUNet, SwinIR and the
`swin_unet` ones of waifu2x. Those of SwinIR against JPEG blocks differ near the right and lower
edges, as they fill frames with a mirror image and not with the last sample. The one that is left,
SwinIR x8, takes too much memory. On real 1080p frames in tiles, `swin_unet_art/scale2x` and
SwinIR's small one still give the same, and SCUNet differs by 0.003 steps on average and by up to 2.5.

- A network for 3 planes takes RGB clips, and one for 1 plane grey ones. One that makes 2 planes of 3
  takes YUV 4:4:4.
- Those of DPIR take one more plane, with the strength. `extra_plane` fills it: with 5 / 255 for a
  strength of 5.
- The models of waifu2x called `scale2.0x` that do not enlarge (`enlarges()` is 1) are for a clip
  that was enlarged by `resize` before.
- Real-CUGAN's models called `pro` are for samples from 0.15 to 0.85: multiply by 0.7 and add 0.15
  before, and undo that afterwards.
- Large frames are cut into tiles. They overlap by as much as the network looks around, so they
  change nothing, up to 64 samples. DPIR looks further: see above.
- `cunet` and Real-CUGAN scale planes by their mean over the whole picture. All tiles make that mean
  together, which takes more memory. With a mean for each tile, a real film frame was wrong by up
  to 130 steps of 8-bit video.
- The network may have these steps: convolutions of any window and stride, also transposed, but not in
  groups or with gaps; PReLU, leaky ReLU, ReLU, sigmoid, clip; sums, products and the like with pictures,
  numbers, and a number for each plane; joining, splitting, cutting, padding and resizing;
  blocks to planes and back; means of planes; and fetching samples from other places. Opsets 9
  to 20 were tried.
- Attention has to be that of Swin: windows with sides of up to 16 samples, where every other step
  may shift them. The file may also normalise the planes of each sample, and use GELU. Attention over
  whole pictures, and that between planes, do not run.
- Networks with attention are slow. The middle one of SwinIR that doubles the
  size takes 26 seconds for a 1080p frame on that card.
- For RIFE there is `rife`.
- Interlaced frames and linear light are refused. Samples are held between 0 and 1, before and after.

A plugin can give a network several frames, numbers and places with `NetworkInputs` and
`NetworkModel::run` (decision 0039).

### New frames between others, with RIFE

`rife` changes the frame rate like `interpolate`, but a network makes the new frames:

```rust
fn sixty(clip: Clip) -> Result<Clip> {
    let model = NetworkModel::open("rife_v4.6.onnx")?;
    let mut floats = Conversion::default();
    floats.sample = Some(SampleFormat::F32);
    floats.layout = Some(PlaneLayout::Rgb);
    let mut settings = RifeSettings::default();
    settings.rate = RifeRate::Exactly(Rational::new(60, 1));
    clip.convert(&floats)?.rife(&model, &settings)
}
```

The files are in the folder `rife` of vs-mlrt's models. The ten of its main
archive, 4.0 to 4.10, and nine newer ones up to 4.26, give what ONNX Runtime gives, to 0.001 steps of
8-bit video.

On 2027-01-01 every second frame was taken out of ten real 1080p clips, and made again. This is how
near those came to the real frames, in the mean of 16 frames of each:

| Measure | `interpolate` | RIFE 4.0 | RIFE 4.6 | RIFE 4.10 | RIFE 4.15 | RIFE 4.25 lite | RIFE 4.26 |
|---|---|---|---|---|---|---|---|
| SSIMULACRA2 (more is better) | 2.8 | 2.7 | 6.7 | 5.4 | 10.1 | 0.8 | 5.2 |
| Butteraugli, 3-norm (less is better) | 13.7 | 13.0 | 12.5 | 12.8 | 12.1 | 13.3 | 12.6 |
| XPSNR in dB (more is better) | 35.2 | 34.8 | 35.3 | 35.3 | 35.7 | 34.7 | 35.1 |
| New frames a second, on the Arc A750 | [more than 100](#speed) | 18 | 16 | 9 | 10 | 15 | 11 |
| The same on the Radeon RX 6800 XT, before decision 0042 | | 24 | 21 | 11 | | | |

4.15 came nearest. The newer ones measured are not nearer.

RIFE is ahead where blurred things move fast in front (`pedestrian_area`, `rush_hour`) and in
`sunflower`. `interpolate` is ahead where the camera moves past many details (`park_joy`,
`old_town_cross`, `crowd_run`), and it needs no file.

- `scene_change` is the mean difference between two frames from which on they are of different
  scenes. In 43,000 frames of a real episode, the default of 0.1 found 519 of 537 cuts. It also saw
  one in 0.7 % of the other frames, such as at flashes and fast movement. There the nearer frame is
  shown again.
- It looks anywhere in a frame, so frames are not cut into tiles. 4K frames fit, and the Arc makes 2 to 3
  new ones a second with version 4.6.
- Only the files in the folder `rife` fit, and not those in `rife_v2` or for ensembles. There is no
  setting for `scale`, which lets old versions follow faster movement in large frames.

## QTGMC

`crates/revontulet-scripts` puts filters together from the built-in ones and the plugins
(decision 0023). `qtgmc` is the deinterlacer of that name, after the version in vs-jetpack
(MIT). It makes a frame for each field in these steps:

1. nnedi3 fills in the missing rows of each field. They shimmer.
2. The motion is looked for in a soft version, whose rows were filled in on a cubic curve.
3. A mean along the motion takes the shimmer away, and some detail with it.
4. That is sharpened, but not beyond what other frames show at the same place.
5. A second, weaker mean cleans up. Where all of this together changed something more than a few
   rows high, that is taken back, as shimmer is thin.

`source_match` brings back what the means lost, and `lossless` the rows of the source.

The means take a part of the noise and grain away too, the more the weaker it is. With `noise`,
`dfttest` finds it before that, in frames moved along with the picture, and `qtgmc` gives a part
of it back. A field has the noise of half the rows only. The others get new noise, or that of the
next field. `cleans_source` makes everything else from the source without noise, which is for
noisy video.

On 2026-12-31 this was measured on six frames each of three pieces of film, with noise added that
changes samples by 1.3 and by 4 steps. In flat parts, this is how strong grain was compared with
the true frames, in percent, for rows of the source and for the others:

| Settings | 1.3 steps | 4 steps |
|---|---|---|
| Without `noise` | 86, 79 | 94, 81 |
| `noise` as by default, 0.3 back | 102, 84 | 105, 83 |
| All of it back | 134, 103 | 126, 90 |
| `cleans_source`, nothing back | 54, 51 | 64, 60 |
| `cleans_source`, 0.3 back | 65, 57 | 73, 62 |
| `cleans_source`, all of it back | 94, 78 | 92, 70 |

On 2026-12-30 it was compared with the original on the ten pieces of film that the motion plugin
was measured on. They were made interlaced, and four frames of each compared with the true ones.
The original had 1000 for `thscd1`, as with its own 180 it did nothing on at least three of them.
These are the means:

| Measure | `bwdif` | `nnedi3` | Original | `qtgmc` | Original, matched twice | `QtgmcSourceMatch::Twice` | Original, lossless | `QtgmcLossless::AtTheEnd` |
|---|---|---|---|---|---|---|---|---|
| SSIMULACRA2 (more is better) | 68.7 | 67.0 | 67.5 | 68.5 | 72.0 | 71.7 | 73.3 | 72.9 |
| Butteraugli, 3-norm (less is better) | 1.93 | 2.18 | 2.30 | 2.10 | 1.71 | 1.70 | 1.75 | 1.74 |
| XPSNR in dB (more is better) | 42.2 | 41.7 | 41.4 | 41.7 | 42.5 | 42.7 | 43.2 | 43.3 |
| PSNR of the brightness in dB | 39.7 | 39.5 | 39.1 | 39.4 | 40.5 | 40.5 | 40.8 | 40.9 |

They compare single frames, so they do not show how much less a clip shimmers. By default both
also clean grain away, which counts as an error here. On an Arc A750 that did other work too, a
1080p frame took 140 to 160 ms by default, of which nnedi3 needed 65 to 90, and 270 to 340 ms
when matched twice.
A Radeon RX 6800 XT without other work took 43 to 47 ms, of which nnedi3 needed 14, and 72 to 75 ms
matched twice.

On 2027-01-01 `nnedi3` got much faster on that Arc, and more work may wait for the GPU at once (32
submissions in place of 4). On the film below, `QtgmcSourceMatch::ThreeTimes` took 65 ms for a
frame after that, and 233 before. The default takes 62 now. The Radeon was not measured again.
Later that day small pieces of work began to share a submission, of which 8 may wait. That brought
`ThreeTimes` to 55 ms. With `smooth_frames` at 0 it was 48 ms before and 30 after.

### A whole script on grainy film

On the same day a script that somebody uses was compared with the same steps here, on 30 seconds
of 1080p film with strong grain. The film was made interlaced for it, so the true frames are known.
The script deinterlaces with vs-jetpack's QTGMC, matched three times. Then it takes a mean along
the motion with three frames before and after, which were sharpened with CAS. Here those are
`qtgmc`, `contrast_adaptive_sharpen` and `degrain_from`. These are means over every 12th frame:

| Measure | Script, deinterlaced | `qtgmc` | Whole script | The same here |
|---|---|---|---|---|
| SSIMULACRA2 (more is better) | 79.8 | 81.2 | 71.6 | 73.6 |
| Butteraugli (less is better) | 1.00 | 0.97 | 1.40 | 1.32 |
| XPSNR of the brightness in dB (more is better) | 41.3 | 41.6 | 39.6 | 39.9 |

Against the true frames, grain that was removed counts as an error. So two scenes were also
compared where the camera stands still, with the mean of many other frames, which has hardly any
grain. That was only done where nothing moves:

| Measure | Film | Whole script | The same here |
|---|---|---|---|
| Distance from the picture without grain, in steps | 1.05 | 0.66 | 0.62 |
| Finest detail, of 1 | 1.02 | 0.81 | 0.82 |
| Fine detail, of 1 | 1.01 | 1.06 | 1.04 |

Both are as good as the same to the eye. `most_difference` was half of the script's `thsad`, and
`scene_difference` half of its `thscd1`. The script made 21 frames a second on a CPU with 36
threads, of which it had 24. Here it was 11.6 on the Arc A750, so that CPU is still faster.

### Repairing what another deinterlacer did

`repair_deinterlaced` is for video that was deinterlaced badly, with a frame for each field. It
takes one field from each frame, as those rows are often untouched, and fills in the others anew.
Where a frame hardly differs from the next one along the motion, it stays as it is
(`difference`). `remove_shimmer` is for full frames whose fields are no longer known. It
does the steps of QTGMC without filling in rows, so it cannot make bad rows good.

On 2026-12-31 both were measured on the ten pieces of film from above, made interlaced and then
full frames again in three ways: with each row twice, on a cubic curve, and with nnedi3. The
original was measured on the same frames, with 1000 for `thscd1` as above. These are the means
over four frames of each:

| Clip | SSIMULACRA2 | Butteraugli, 3-norm | XPSNR in dB | PSNR in dB |
|---|---|---|---|---|
| Each row twice | 46.7 | 4.08 | 37.4 | 34.2 |
| `repair_deinterlaced` | 68.5 | 2.11 | 41.6 | 39.3 |
| The original's `repair` | 67.3 | 2.29 | 41.3 | 39.0 |
| Cubic curve | 66.5 | 2.11 | 41.5 | 39.1 |
| `repair_deinterlaced` | 68.7 | 2.09 | 41.7 | 39.4 |
| The original's `repair` | 67.5 | 2.27 | 41.4 | 39.1 |
| `remove_shimmer` | 68.7 | 2.03 | 41.7 | 39.3 |
| The original's `deshimmer` | 67.6 | 2.22 | 41.4 | 39.0 |
| nnedi3 | 67.0 | 2.18 | 41.7 | 39.5 |
| `remove_shimmer` | 68.5 | 2.09 | 41.8 | 39.4 |
| The original's `deshimmer` | 67.6 | 2.27 | 41.4 | 39.1 |
| `qtgmc` from the fields | 68.5 | 2.10 | 41.7 | 39.4 |

On each row twice, `remove_shimmer` only got to 48.6 (the original's `deshimmer`: 45.3). As
above, these numbers do not show how much less a clip shimmers.

Differences from the original, on purpose:

- `smooth_difference` and `final_difference` are half of the original's numbers by default. That
  counts how much blocks differ in another way, with about twice the result.
- Blocks count as changed from a difference of 400 on, which is about 800 in the original. That
  has 180. On clips with grain it then takes every frame for another scene, and gives back what
  nnedi3 made.
- The motion search is that of the motion plugin with its own `smoothness`.
- Whether whole numbers use the full range is a setting, `range`. The original asks the frames.
- `repair_deinterlaced` also takes an odd number of frames. The last frame of a scene is compared
  with the one before it. The original never fills in rows there. `difference` is about 8 times
  the original's `ml`: 16 times as for `motion_mask`, and half of that for the reason above. The
  other settings of that mask are missing.
- The motion blur is missing, as `motion_blur` of the motion plugin does that afterwards. Clips
  for the motion search cannot be given.
- Only `dfttest` can look for noise (`func`), and `func_comp_args` and `stabilize_comp_args` are
  missing. New noise depends on two rows above and two below. In the original it is one row on one
  side. `noise` gives a part back by default, and is refused if it gives none back and does not
  clean the source either. With `QtgmcLossless::AtTheEnd`, the source's rows get no noise on top of
  their own, unless `cleans_source` took it away. In the original they do.
- Only nnedi3 can fill in rows, with the same settings for `source_match`.
- `smooth_frames`, `final_frames` and `limit_radius` go up to 3.
- Each mean has one strength for all planes and distances: `thsad2` is missing. `limit_margin` is
  the same in both directions.
- `degrain_args`, `comp_args` and `anti_comb` are missing. For one frame per frame (`fps_divisor`),
  use `select_every`.
- These cannot be set: all of `prefilter` and `analyze`, `scale` of `back_blend`, those of
  `mask_shimmer`, and all of `source_match` but how often.

## Removing halos and ringing

`dehalo_alpha`, `fine_dehalo`, `fine_dehalo2`, `vine_dehalo`, `dering` (known as HQDering),
`edge_cleaner` and `yahr` in `crates/revontulet-scripts` follow those of vs-jetpack (MIT). Tests
hold them to its results inside the picture: `dehalo_alpha`, `fine_dehalo` and `dering` in floats,
to a fifth of a step of 8-bit video, and in 8 bits `edge_cleaner` to one step and `yahr` to two.
Differences on purpose:

- At the edges of the picture the last samples repeat, where the original mirrors them. `dering`,
  `edge_cleaner` and `yahr` leave the outermost samples as they are.
- They always work on the brightness alone.
- `fine_dehalo2` finds edges with a square of 3x3 weights. The original uses the same nine numbers
  as one row or column, and so hardly finds any. It also weighs samples in reverse for level lines.
  On a drawn picture with a second ring, this one removed 38 % of the ring, and the original
  5 to 10 %. Tests hold it to the original with these two changes, in 16 bits. In floats the
  original does not limit its masks to black and white, and this one does. `mask_radius` is
  missing, as it changes nothing there. So are `mode` and `attach_masks`.
- `vine_dehalo` removes more noise than halos: on drawn lines, the original took away about 60 % of
  the noise, but 7 % of a halo of 5 steps, 5 % of one of 10 steps and 2 % of one of 28. Three
  things differ from the original, which move samples by up to half a step: its blur leaves out one
  weight on one side, it enlarges down before across, and it puts the enlarged picture in place
  with another kernel. With these changed, tests hold it to the original in floats to a twentieth
  of a step. Its `sharp` made the picture softer the higher it was, so here is `enlarged_part`
  instead: `sharp` 0.5 is 0.645, and 1 is 0.503. It works in floats and rounds once. A sample that
  is no number spreads to those around it. Other kernels, other ways to enlarge, several strengths
  and the settings of `nl_means` are missing.
- `dehalo_alpha` and `fine_dehalo` run once. For several rounds, call them again. `edgeproc`,
  `contra`, `pre_ss`, other edge masks, different radii across and down, and blurs of your own are
  missing.
- `edge_cleaner` and `yahr` move samples with `warp_sharp`, so with the edge mask and the blur of
  aWarpSharp2. The original has others for these, and another warp. For the comparison it was given
  all three as aWarpSharp2 has them.
- `edge_cleaner` looks for weak detail with the same limits in every format. In the original they
  change with the range, and with floats they do not fit.
- `dering` follows edges from their strong parts for four samples, on the GPU, and not to their
  end on the CPU. On a test picture, sixteen samples hardly came closer to the original.
  `msmooth`, `minp` and `ref` are missing, as are a mask of your own and other modes of `repair`.

## Smoothing jagged edges

`based_aa` follows the function of that name in vs-jetpack (MIT). It enlarges the brightness, makes
each field new from the other one with `eedi3`, first the rows and then the columns, shrinks the
picture again and takes the result at strong edges. Its `rfactor`, `mask_thr`, `pscale` and
`postfilter` are `enlargement`, `edge_strength`, `scaling` and `cleans_halos`.

Tests hold it to results of the original for four mixes of settings, on a picture of soft lines with
steps. The original enlarged it with the same small `nnedi3`, the width first, and with Spline36 as
the last step. Then no sample is off by more than 0.9 steps of 8-bit video, and in its own size all
are equal. With an `enlargement` of 1.5 up to 2 steps, as this scales once more. Differences on
purpose:

- `nnedi3` enlarges by default. In the original it is ArtCNN with the weights `R8F64`, for which
  `Doubler::ArtCnn` is the setting here, as users download them. It was not compared with that.
- The bilateral filter that cleans halos is exact. The original's leaves out some samples. For the
  comparison it had an exact one.
- The original can leave out what is far from edges while it looks for directions. That saves time
  there. Here `eedi3` always looks at the whole picture.
- A mask, a scaler, filters before and after, and another way to smooth edges cannot be given. The
  mask cannot be shown (`show_mask`), and the filter that cleans halos has fixed strengths.
- `enlargement` goes from 1 to 4. The original also shrinks first, with an `rfactor` below 1. With 1
  it makes odd sizes even, which are refused here.

Where edges are hard steps without anything between, `cleans_halos` takes back nearly all, as in the
original. Switch it off for such pictures.

The `guide` of `bilateral` in the smoothing plugin was made for this. It says which samples are alike.

On a real 1080p clip it takes 121 ms per frame on a Radeon RX 6800 XT and 323 ms on an Arc A750, as
`eedi3` runs four times at twice the size. With an `enlargement` of 1.5 it takes 68 and 204 ms, and
with 1 it takes 34 and 116 ms. The Radeon was measured before `eedi3` got faster on 2027-01-02.

## Smoothing with a guide

`guided_filter` follows the function of that name in vs-jetpack (MIT). For each sample it finds the
line that best turns the guide into the picture around it, and takes the sample from that. So edges of
the guide stay, and gradients stay smooth. `guidance`, `thr` and `mode` are `guide`, `strength` and
`edge_method`, whose `Contrast`, `Weighted` and `Gradient` are the original, weighted and gradient mode.

Tests hold it to results of the original for five mixes of settings: no sample is off by more than
0.02 steps of 8-bit video (2026-12-31). The original had `std.BoxBlur` for that. Differences on
purpose:

- Beyond the edges the last sample repeats. The original's own blur mirrors the picture.
- It takes whole numbers too, and works in floats inside. The original needs floats.
- Next to perfectly flat parts, the original smooths by what rounding leaves over, which differs with
  the brightness. Here variances that small count as none, so pictures with flat parts differ.
- U and V, or green and blue, are measured for themselves in `Weighted` and `Gradient`. The original
  takes the average and minimum of the first plane for all.
- `strength` always counts as in the original's limited range. Full range there makes it 256/220 times
  as strong for brightness, and 256/225 times for colours.
- Whole numbers keep their range inside, so limited range has less contrast than the same clip in
  floats. The same `strength` then acts about 1.4 times as strong: `convert` to floats first for equal
  results.
- `radius` and `strength` count for all planes, and all are filtered. Working at a smaller size
  (`down_ratio`) and a Gaussian blur (`use_gauss`) are missing.

A float sample that is infinite or no number spoils those around it.

On a real 1080p clip it takes 10 ms per frame on a Radeon RX 6800 XT and 60 ms on an Arc A750. With
`Contrast` it takes 8 and 50 ms.

## Removing strong banding

`remove_banding` has two methods, after `mdb_bilateral` and `pfdeband` of vs-jetpack (MIT). Both use
`deband` and take back what it changed too much with `limit_change`:

- `three_passes` looks at samples far away, then nearer, then near. It is for clean pictures.
- `below_grain` works on a slightly blurred copy, and puts back what the blur took. It is gentler. With
  its defaults it does nothing to 8-bit clips, as it allows less than one step: `convert` them first.

The distances are random, so no sample has to equal the original's. Tests compare what is left of
the banding instead (2026-12-31), on a gradient of 1 step of 8-bit video in 24 columns, stored in whole
steps. This is the root mean square of the difference from the true gradient, in such steps, and the
same for means over 9 by 9 samples, where only banding is left:

| | Difference | Banding | Original |
|---|---|---|---|
| Before | 0.289 | 0.165 | |
| `deband`, as in the original's defaults | | | 0.252, 0.105 |
| `three_passes` | 0.038 | 0.009 | 0.040, 0.010 |
| `below_grain` | 0.229 | 0.102 | 0.228, 0.101 |
| `below_grain`, thresholds of `three_passes` | 0.147 | 0.017 | 0.145, 0.016 |

The same with grain of up to 2.4 steps, which should stay:

| | Difference | Banding | Original |
|---|---|---|---|
| Before | 0.289 | 0.165 | |
| `three_passes` | 0.316 | 0.114 | 0.313, 0.116 |
| `below_grain` | 0.303 | 0.162 | 0.303, 0.162 |
| `below_grain`, thresholds of `three_passes` | 0.433 | 0.152 | 0.431, 0.149 |

So under strong grain neither does much, and `below_grain` hardly anything: its blur is too small for
that. With a quarter of the grain, `below_grain` with the higher thresholds is best: 0.269 and 0.024,
against 0.367 and 0.051 for `three_passes`.

Differences on purpose:

- Thresholds are in steps of 8-bit video, so `thr` is 257 times as much. The first of three passes
  has exactly half of it, where the original rounds that to a whole `thr`.
- Each pass looks at other random places. In the original they follow from the same seed.
- The third pass looks 1 sample far at least. With a `radius` of 1, the original leaves it out.
- The blur is always the bell curve. Another filter for the banding (`debander`) and another clip to
  measure against (`ref`) cannot be given.

These stand in for `GradFun3` of fvsfunc, which is not ported: it needs parts of muvsfunc, which has no
licence. A mask that keeps detail can be laid over the result with `merge`.

On a real 1080p clip `three_passes` takes 1.7 ms per frame on a Radeon RX 6800 XT and 11 ms on an Arc
A750, and `below_grain` 1.4 and 11 ms.

## Small scripts

These are in `crates/revontulet-scripts` too. Tests hold the masks, other than `scene_starts`,
`combed_frames`, `comb_mask` and `area_mask`, and `fix_edge_lines` to what the originals make in 8 bits, 16 bits
or floats, inside the picture: `fading_subtitle_mask` and `dark_edge_mask` to two steps of 8-bit
video, the others to one.

| Script | After | Does |
|---|---|---|
| `crossfade` | kagefunc | fades from one clip into the next |
| `overlay` | havsfunc | lays a clip over another, at a place and with a mask |
| `fix_edge_lines` | `rektlvls` of rekt, `FixBorderBrightness` of vs-jetpack | corrects rows and columns that are too dark or too bright, or wrong in U and V |
| `subtitle_mask` | `hardsubmask` of kagefunc | finds subtitles in the picture, with a clip without them |
| `fading_subtitle_mask` | `hardsubmask_fades` of kagefunc | the same for any colour, and while they fade |
| `descale_mask` | `mask_descale` of kagefunc | finds what was not enlarged with the rest |
| `dark_edge_mask` | `retinex_edgemask` of kagefunc | edges, also in dark scenes |
| `area_mask` | | white in a rectangle with soft rims, to filter a part of the picture |
| `scene_starts` | `SCDetect` of VapourSynth | marks frames where a scene begins |
| `combed_frames` | `IsCombed` of TDeintMod | marks frames that need deinterlacing |
| `comb_mask` | `CombMask` and `CombMaskMT` of vszip | shows where a frame needs deinterlacing |
| `detail_mask` | vs-jetpack | finds texture and edges |
| `line_mask` | vs-jetpack | finds lines and what is next to them, but not faint texture |
| `ringing_mask` | vs-jetpack | finds the places next to edges where ringing is |
| `texture_mask` | vs-jetpack | finds faint texture away from edges |
| `bright_text_mask` | `luma_credit_mask` of vs-jetpack | finds bright text, such as credits |
| `remove_colour_noise` | `CCD` of zsmooth | removes noise from the colours alone, comparing whole colours |
| `smooth_colours_over_time` | `Cnr4` of zsmooth | removes noise from the colours alone, with the frames before and after |
| `replace_repeated` | `replace_dupes` of soifunc | makes frames anew that only repeat the one before |
| `undo_decimation` | `decimation_fixer` of soifunc | makes frames that were removed by mistake |
| `contrasharpen` | `contrasharpening` of vs-jetpack | brings back sharpness that a noise filter took away |
| `contrasharpen_dehaloed` | `contrasharpening_dehalo` of vs-jetpack | the same after removing halos |
| `fine_sharp` | vs-jetpack | sharpens fine detail more than edges, with weaker halos than usual |
| `soothe` | vs-jetpack | makes a sharpened clip calmer, by comparing frames |
| `darken_lines` | `fast_line_darken` of vs-jetpack | makes lines of drawings darker, and thinner if you like |
| `deblock_qed` | vs-jetpack | removes the edges of 8x8 blocks, and what they left inside the blocks |
| `vinverse` | vs-jetpack | removes what is left of combing |
| `remove_field_leftovers` | `mpeg2stinx` of vs-jetpack | removes combs that compressing telecined video made |
| `deblend` | `deblend`, `deblend_bob` and `deblend_fix_kf` of vs-jetpack | takes frames apart that are blends of two |
| `even_out_fades` | `FixInterlacedFades` of vs-jetpack | repairs fades in which every second row is brighter |
| `in_linear_light` | `LinearLight` of vs-jetpack | uses any filter on values proportional to light |
| `good_resize` | `good_resize` of soifunc | resizes with methods that suit each part |
| `filter_along_motion` | `MCDenoise` of soifunc | lets any filter that looks at frames in a row follow motion |

Other masks take a few lines. This shows how much the samples around differ, as `range_mask` of
vs-jetpack does with its default radius:

```rust
let largest = clip.clone().grow(2, MaskShape::Round)?;
let smallest = clip.shrink(2, MaskShape::Round)?;
let difference = PlaneFormulas::all(Formula::clip(0) - Formula::clip(1));
let mask = largest.calculate([smallest], &difference)?;
```

This takes fine detail from one clip, such as a sharper stream, and all else from another, such as a
disc. `frequency_merge` of vs-jetpack is for that. Use it in 16 bits or floats, as it rounds three
times:

```rust
let soft = |clip: Clip| clip.blur(Blur::Gaussian(1.5), Blur::Gaussian(1.5));
let detail = Formula::clip(1) - Formula::clip(2);
let merged = PlaneFormulas::all(Formula::clip(0) + detail);
soft(disc)?.calculate([stream.clone(), soft(stream)?], &merged)
```

This keeps what a filter made between the darkest and the brightest that the source shows at the same
place of a thing, in this frame and the two around it, as `mc_clamp` of vs-jetpack does:

```rust
let motion = source.clone().find_motion(&MotionSearchSettings::default())?;
let moved = |offset| {
    let mut settings = CompensateSettings::default();
    settings.offset = offset;
    source.clone().compensate(&motion, &settings)
};
let sources = [source.clone(), moved(-1)?, moved(1)?];
let [now, before, after] = [1, 2, 3].map(Formula::clip);
let least = now.min(before.clone()).min(after.clone());
let most = now.max(before).max(after);
filtered.calculate(
    sources,
    &PlaneFormulas::all(Formula::clip(0).clamp(least, most)),
)
```

This removes banding, but not where there are edges, also in dark scenes. `retinex_deband` of soifunc
does the same with `clahe` in place of `retinex` inside the mask. Here 1.5 is its default `threshold`
of 24, and the clip has to state its colour range:

```rust
let mut settings = DebandSettings::default();
settings.threshold = 1.5;
settings.chroma_threshold = 1.5;
let is_edge = Formula::clip(0).is_above(31.0).choose(255.0, 0.0);
let edges = clip.clone().dark_edge_mask(1.0)?;
let edges = edges.calculate([], &PlaneFormulas::all(is_edge))?;
clip.clone().deband(&settings)?.merge(clip, edges)
```

This removes banding in three passes, each further away and with less change, as `Deband` of
vs-placebo does with `iterations` set to 3. Its `threshold` is 3.9 times as large as these. The
clip should have more than 8 bits, or be in floats, as little else comes of the later passes. On
a slope in 10 bits the error went from 0.073 steps of 8 bits to 0.045 with the first pass alone, and
to 0.028 with all three (2026-12-31):

```rust
let mut smooth = clip;
for pass in 1..=3_u8 {
    let mut settings = DebandSettings::default();
    settings.radius = 16 * usize::from(pass);
    settings.threshold = 0.77 / f32::from(pass);
    settings.chroma_threshold = settings.threshold;
    settings.seed = u32::from(pass);
    smooth = smooth.deband(&settings)?;
}
```

This is white where it is dark, black where it is bright, and fades between 77 and 128, as
`luma_mask` of vs-jetpack does. For white where it is bright, swap the two
numbers:

```rust
let (white, black) = (77.0, 128.0);
let fade = (Formula::from(black) - Formula::clip(0)) * 255.0 / (black - white);
clip.plane(0)?
    .calculate([], &PlaneFormulas::all(fade.clamp(0.0, 255.0)))
```

This finds all lines, faint ones in the dark too, as `limited_linemask` of vs-jetpack does. What the
first loop adds is its `tcanny_retinex`. On a large picture in floats the whole mask was 0.9 steps of
8-bit video from the original on average, and 19 at most (2026-12-31). For the widest surroundings
the original takes the mean of the frame, and it does not hold what `retinex` makes to white:

```rust
let brightness = clip.plane(0)?;
let soft = Blur::Gaussian(1.0);
let blurred = brightness.clone().blur(soft, soft)?;
let ends = [blurred.clone().plane_minimum(), blurred.clone().plane_maximum()];
let [sample, least, most] = [0, 1, 2].map(Formula::clip);
let stretched = (sample - least.clone()) * 255.0 / (most - least);
let mut full = ColourDescription::default();
full.range = ColourRange::Full;
let stretched = blurred
    .calculate(ends, &PlaneFormulas::all(stretched))?
    .set_colour(full);

let mut edges = EdgeMaskSettings::default();
edges.blur = 1.0;
let thin = [(-1, -1), (1, -1), (-1, 1), (1, 1)]
    .into_iter()
    .fold(Formula::clip(0), |least, (x, y)| {
        least.min(SampleRead::clip(0).shifted(x, y))
    });
let mut masks = Vec::new();
for cut in [0.000_125, 0.002_5, 0.005_5] {
    let mut retinex = RetinexSettings::default();
    retinex.sizes = vec![50.0, 200.0, 350.0];
    retinex.cut_bright = cut;
    let found = stretched.clone().retinex(&retinex)?.edge_mask(&edges)?;
    masks.push(found.calculate([], &PlaneFormulas::all(thin.clone()))?);
}
for threshold in [0.011, 0.013] {
    masks.push(brightness.clone().line_mask(255.0 * threshold)?);
}
edges.blur = 0.0;
edges.operator = EdgeOperator::Kirsch;
let sum = (1..=masks.len()).fold(Formula::clip(0), |sum, clip| sum + Formula::clip(clip));
brightness
    .edge_mask(&edges)?
    .calculate(masks, &PlaneFormulas::all(sum.min(255.0)))
```

This shows a mask in false colours, from dark blue for black over green to dark red for white, as
`ColorMap` of vszip does with `jet`:

```rust
let colour = |middle: f32| {
    let apart = (Formula::clip(0) * 4.0 / 255.0 - middle).abs();
    let strength = (Formula::from(1.5) - apart).clamp(0.0, 1.0);
    mask.clone()
        .calculate([], &PlaneFormulas::all(strength * 255.0))
};
let mut shown = ColourDescription::default();
shown.matrix = MatrixCoefficients::Identity;
shown.range = ColourRange::Full;
let picture = colour(3.0)?.join_planes([colour(2.0)?, colour(1.0)?], PlaneLayout::Rgb)?;
Ok(picture.set_colour(shown))
```

`tests/recipes.rs` runs the last seven. `ImageRead` of vszip has no counterpart, as `open` opens
pictures too.

Differences on purpose:

- `crossfade` begins with the first frame of the next clip. The original begins with its second.
- `overlay` needs both clips in one format. In 4:2:0 and 4:2:2, U and V take the mean of the mask
  over each of their samples, where the original takes one of its samples. The other ways to mix are
  missing: `calculate` makes them in one line each, before the overlay.
- `subtitle_mask` follows letters for 32 samples from where they meet their border, on the GPU, and
  not to their end on the CPU. A larger filled area stays open in the middle.
- `overlay` needs even sizes where U and V have half the columns or rows.
- `least` of `fading_subtitle_mask` is in steps of 8-bit video: 5000 is 20 here.
- `scene_starts` makes white and black frames in the format of the clip, where `SCDetect` writes
  frame properties. `threshold` is in steps of 8-bit video: 0.1 is 25.5 here. RGB is refused, and
  the original takes red for it. The first frame begins none, where the original marks it if the
  second one begins a scene. For `_SceneChangeNext`, read `SampleRead::clip(1).later(1)`. In the last frame
  that is the frame itself, so leave it out with `Formula::frame().is_below(last)`.
- `combed_frames` makes white and black frames too, where `IsCombed` writes a property, and also
  takes floats. It counts the combed samples as the original's C++ code does (2026-12-31): on eight
  pictures with five sets of settings, and with samples and counts exactly at their limits. In
  floats a sample has to be 0.001 steps beyond the threshold. A step of 8-bit video is 256 steps in
  16 bits, and not 257. RGB is refused, and the original takes red for it. `chroma` is missing.
- `comb_mask` marks the same samples as `CombMask` of vszip 25 (2026-12-31), on eight pictures with
  four sets of settings. Differences:
  - It takes every format, where the originals take 8 bits only.
  - With `CombMetric::Product`, `threshold` is the square root of `cthresh`, so 12 stands for 144. It
    is in steps of 8-bit video that way. If `cthresh` is no square, round the root up a little.
  - `mthresh`, if it is 0, is `motion` at `None`.
  - For `CombMaskMT`, `motion` is `None`, `widens` is off, and `threshold` and `white_from` are the
    square roots of `thY1` and `thY2`. If those are equal, `white_from` is `None`.
  - Combs are also widened into the last column, which the original leaves out.
  - The first and the last row can be combed. `CombMaskMT` leaves them black.
  - Greys are rounded, so they can be a step off those of `CombMaskMT`.
  - In floats a sample has to be 0.001 steps beyond a limit, other than with `white_from`.
- `remove_colour_noise` equals `CCD` of zsmooth 0.20.1 in floats away from the edges, in 4:4:4, 4:2:2
  and 4:2:0 (2026-12-31). `temporal_radius` is `frames`, `points` is `places`, and `ref` is `guide`.
  Differences:
  - `frames` is at most 1, as a shader cannot read more pictures at once. The original goes up to
    10. It leaves the first and last frames as they are, where here the current frame stands in for
    the missing one.
  - The original cuts a third of the square of `threshold` to a whole number in whole-number
    formats. In 8 bits its 4 is like 3.8 here. With that taken into account, 4:4:4 in 8 bits is the
    same but for how exact halves are rounded.
  - In 4:2:0 and 4:2:2 the original rounds the smaller brightness to whole numbers. That changes
    which colours are alike in up to a fifth of the samples in 8 bits.
  - A step of 8-bit video is 256 steps in 16 bits, and not 257.
  - Beyond the edges the last sample repeats, where the original mirrors the picture.
  - Small pictures get a `scale` of 1, where the original refuses them unless it is given.
  - Interlaced frames are refused.
- `smooth_colours_over_time` is `Cnr4` of zsmooth 0.20.1 in its default mode, `tmode=0`. Away
  from the ends of the clip it differs by about half a step of 8-bit video at most in 16 bits, where
  the original cuts differences to whole steps, and by about one in 8 bits, where it rounds twice
  (2026-12-31). `radius` is `frames`, `sense` is `most_difference`, `str` is 256 times
  `strength`, the letters of `mode` are `ColourFalloff::Late` for `o` and `ColourFalloff::Even` for `x`,
  `wmode` is `distance`, and `ref` is `guide`. Differences:
  - What differs by more than the limit never counts. In the original the weight rises again beyond
    it: with default settings a U that jumps by 95 steps is mixed in at 75 %. It
    also takes nothing that differs by more than `str`, even below `sense`.
  - Scenes are found by the filter, and do not have to be marked.
  - Beyond the ends of the clip there is no change, where the original repeats the end frame. The
    first and last frames differ by several steps for that.
  - The original weights each frame once more by its difference, but by so little that it only
    shows as rounding.
  - A sample that is no number stays one, and does not count in other frames.
  - `pow` is `power`, and goes from 0.1 to 10.
  - `tmode` 1 to 4, which clean the frames around first, are missing. To do so, make the `guide` with
    this filter and `frames` set to 1. On a still picture with much noise that left an error of 8.5
    steps, with `frames` set to 3, where the original left 9.0 to 9.7 with those modes, and both
    left 10 without (2026-12-31).
- `detail_mask` without `blur`, and `line_mask`, equal the originals from 4 samples inside the
  picture on (2026-12-31). With `blur` that is a few samples further, and in floats some spots differ
  where a sample is right at a threshold.
- Their thresholds are in steps of 8-bit video: 0.025 is 6.375 here, which the original rounds to 6 in
  8 bits. In whole numbers it also takes strengths above 255 for 255. Only the operators of Kirsch and
  Prewitt can be chosen, and U and V have no mask.
- The defaults of `detail_mask` find the steps of 8-bit banding too, as in the original. To keep
  detail from debanding, use `Prewitt` or an `edge_strength` above 15, or `line_mask`.
- `threshold` of `descale_mask` is in steps of 8-bit video: 0.05 is 13 here. It gives the mask alone. `merge` puts it to
  use.
- `ringing_mask` equals the original in 16 bits, given 8-bit video times 257, to a tenth of a step of
  8-bit video. In 8 bits that rounds more often. In floats it does not end its steps at black and
  white, which makes a very different mask. The five thresholds are three numbers here, for the
  same results: `strong_edges` is from 255 times `thmi` to `thmi + thlima - thlimi`, and `kept_edges` 255
  times `thlimi + brz * (thma - thmi)`. Other operators for edges are missing.
- `bright_text_mask` equals `luma_credit_mask`. `draft` and other operators for edges are missing.
- `texture_mask` equals the original in 16 bits and limited range to a quarter of a step of 8-bit
  video, with both edge strengths times 257/256 and but for its white. That is 235 there and 255 here. In
  8 bits the original rounds 1.75 and 2.5 to the same number, so it does not find the faintest
  texture. In full range and floats it is black everywhere with usual `points`, as it takes them
  for limited range. `points` is `faintest` and `strongest` here, and of `stages` only the
  strengths can be set, as `far_edge_strength` and `near_edge_strength`. `radc` and `thr`, which does next to nothing by default, are missing.
- `flat_mask` of vs-jetpack is not ported. It is white where a sample is some steps darker than
  those around it, which `blur` and a formula can do, and not where it is flat.
- At the edges of the picture the last samples repeat, where the originals mirror them.
- `replace_repeated` and `undo_decimation` move things along their motion, as `rebuild_frames` and
  `interpolate` do. The originals need the neural network RIFE for that.
- `replace_repeated` spreads the movement evenly over all repetitions in a row. The original puts the
  middle between a frame and the next one in place of each, which changes only the last one of a
  row. It also begins to replace again after `max_length`, where a picture that stands still stays
  here. Nothing is replaced where `find_motion` sees that another scene follows. It cannot see that
  if both scenes look much alike.
- Its `threshold` is in steps of 8-bit video too: 0.0005 is 0.13. As it is a mean over the picture, a
  small thing that moves alone, such as a mouth, can stay below it.
- `fine_sharp` was compared with vs-jetpack's on 2026-12-31, on a noisy drawing of 96x64 in floats, with
  three settings, and is at most 0.08 of a step of 8-bit video off, away from the edges. The original
  divides white into 256 steps there and not 255. In whole numbers it rounds
  after each of its steps and cuts off what lies beyond black and white. Here that happens once, at
  the end, so samples near black and white can be some steps apart.
- `fine_sharp` weakens halos, but does not avoid them: a hard edge from 50 to 200 becomes one from 30
  to 220, as with the original. In floats, a sample that is infinite or huge also spoils those within
  two samples of it. One that is no number spoils only itself.
- `softening` of `fine_sharp` is `cstr`. Without it, the original takes a smooth curve through ten
  points. Between and beyond them that swings out: for a strength of 6 it gives 1.27, for 0.25 it is
  -0.05 and for 20 it is -1. Here straight lines join the same points, so both agree at a strength of 2.
- `soothe` finds other scenes by itself. The original needs frames that say where one begins. It was at
  most 0.08 of a step off too.
- `darken_lines` equals the original in floats, away from the edges. The original lets strong
  `thinning`, here from 6 on, make lines brighter than what is around them. Here it stops before.
  `strength` is 128 times less there, `thinning` 16 times, and `most_contrast` is 255 divided by
  `protection` + 1. `brightest` is taken as it is, and the original converts it from limited range for
  floats: 191 is 204 then.
- `fine_sharp` and `soothe` change the brightness alone, or all of RGB, and not U and V.
- For generated 1080p, `fine_sharp` takes 1.6 ms per frame on a Radeon RX 6800 XT and 8 ms on an Arc
  A750, with `soothe` after it 3.0 and 22 ms, and `darken_lines` 1.0 and 6.5 ms, or 1.3 and 7.5 ms with
  `thinning`.
- `deblock_qed` equals vs-jetpack's on a blocky picture of 96x64 (2026-12-31): exactly in 8 bits, and
  to 0.02 of a step in 16 bits and floats. `quant`, `alpha` and `beta` are `strength`,
  `alpha_offset` and `beta_offset`, the first of each pair in `borders` and the second in `insides`.
  `chroma_mode` is `colours`, which has no effect in RGB. Its `interlaced` is missing: separate the
  fields first. So is `planes`: the brightness is always filtered. A sample at the border of a block
  that is infinite or no number spoils the inside of that block too.
  With generated 1080p, it takes 2.1 ms per frame on the Radeon and 6.3 ms on the Arc, and a single
  `deblock` 1.1 and 2.7 ms.
- `vinverse` and `even_out_fades` equal vs-jetpack's in floats, on pictures of 96x64 with combing and
  with a fade (2026-12-31): to 0.001 of a step. `vinverse` repeats the last row at the top and bottom,
  where the original mirrors, so three rows there differ. `sharpness` is `contra_str`,
  `kept_if_unlike` is `scl` and `most_change` is `amnt`, which always counts here: floats never
  change by more than 255 steps. Other blurs cannot be chosen, and `planes` is missing. Where two
  changes are equally large but point to different sides, rounding can decide in the original.
- `even_out_fades` takes any format, and the original only floats. Whole numbers are rounded, so fields
  can stay one step apart, which shows in a dark fade: convert to 16 bits or floats before.
  `AVERAGE` is `Average` and `MATCH` is `Nearer`. `colour` is 255 times `color`, plus 128 for U and V.
  A whole picture as the colour of the fade is missing, and so is `planes`. A sample that is infinite
  or no number spoils its whole frame.
- `fix_edge_lines` follows `rektlvls` for the brightness and `FixBorderBrightness` for U and V, where
  `brighter` is 100 times its number less 100. That one multiplies the brightness by such a number too,
  and can protect other ranges than black and white, which are both missing. It also leaves the lowest
  and the highest numbers of U and V alone, which are corrected here. Where a row and a column cross,
  whole numbers are rounded, and cut off at the ends of their range, after each of the two.
- `deblend` chooses and calculates frames by the same rules as vs-jetpack's, which were checked by
  running the original (3.0.0, 2026-12-31). There, combed frames and scenes come from what `vfm` writes into
  frames. `deblend_bob` is `BlendedSource::Bobbed`, and gets `vinverse` too, unless it is turned off.
  `deblend_fix_kf` is `scene_starts`. A `combed` clip that is white throughout does what leaving out
  `fieldmatched` does there. `decomber` can only be `vinverse` or nothing. The original asks for fields
  matched with `field=3` in `vfm`, for which `matches_first_field` of `match_fields` is the nearest
  setting. All frames keep the time and the field order that the matched clip states.
- `remove_field_leftovers` equals vs-jetpack's `mpeg2stinx` to 0.001 of a step in floats, away from the
  edges of the picture, but only after a fault there is repaired (3.0.0, 2026-12-31): `BWDIF` drops a
  clip given as `edeint`, so what `nnedi3` made is not used. `compares_frames` is `mask`. Other
  interpolators cannot be chosen, and there is one `radius` for both directions, up to 3. Whole
  numbers are rounded once, at the end. A sample that is infinite or no number changes others up to
  9 rows and columns away. With generated 1080p, it takes 77 ms per frame on the Radeon and 280 ms on
  the Arc, as `nnedi3` runs twice.
- With generated 1080p, `vinverse` takes 0.9 ms per frame on the Radeon and 3.6 ms on the Arc, and
  `even_out_fades` 1.3 and 4.6 ms.
- `contrasharpen` and `contrasharpen_dehaloed` repeat the last sample at the edges of the picture, where
  the originals mirror it. Away from there, floats differ from them by less than 0.001 of a step.
  They change the brightness alone or all of RGB. Other limits (`mode`) and sharpeners (`sharp`)
  are missing. In whole numbers, they round less often than the originals.
- `in_linear_light` turns BT.709 into light as H.273 says, and zimg as a plain power of 2.4. As the
  way back is the same curve, a resize differs a little, most of all in the dark. In sRGB, where both
  have the same curve, floats differ by less than 0.05 of a step away from the edges.
- `good_resize` doubles a side up to three times, and moves the picture back into place with Spline36
  before the last step. The original does both in one. Its `anime` is `Doubler::ArtCnn`, with
  weights that you download. That is [better](#doubling-the-size-with-artcnn) for other video too.
- `filter_along_motion` takes the motion from the script and works with any number of frames that it
  is known for. The original searches by itself, with 2 frames to each side, and moves single
  samples with `Flow`, where this moves blocks.
- `replace_repeated` leaves out `PlaneStatsDiff`, which the original writes into frames.

This is what `deblock_qed` and plain `deblock` with its `borders` do to 10 real 1080p clips, compressed
with MPEG-2 at 6 Mbit/s: 4 frames of each, on average (2026-12-31). `insides.strength` is always 2 more
than `borders.strength`. The gain is small either way. Too much strength costs less detail with
`deblock_qed`.

| Filter, `strength` | SSIMULACRA2 (more is better) | Butteraugli (less is better) | XPSNR in dB (more is better) |
|---|---|---|---|
| none | 35.85 | 2.808 | 37.00 |
| `deblock_qed`, 20 | 36.70 | 2.787 | 37.09 |
| `deblock_qed`, 24 (the default) | 36.55 | 2.770 | 37.14 |
| `deblock_qed`, 36 | 34.58 | 2.772 | 37.12 |
| `deblock`, 20 | 36.64 | 2.785 | 37.12 |
| `deblock`, 24 | 36.41 | 2.762 | 37.18 |
| `deblock`, 36 | 33.08 | 2.782 | 37.07 |

In four real 1080p clips, every fourth frame was made to repeat the one before. `replace_repeated`
found all of them, and changed nothing in the clips as they were. This is how far the frames are from
the true ones on average, in steps of 8-bit video (2026-12-31):

| Clip | Repeated | `replace_repeated` |
|---|---|---|
| `park_joy` | 22.7 | 5.2 |
| `sunflower` | 6.7 | 2.5 |
| `old_town_cross` | 6.7 | 3.9 |
| `rush_hour` | 4.7 | 2.6 |

Where nothing repeats, it takes about 2 ms per frame on a Radeon RX 6800 XT, and 10 ms on an Arc A750.
Only frames that repeat need the search for motion. As with `pick_by`, all frames pass through main
memory. At 4K, set both memory budgets to 4 GiB or more. With the usual 2 GiB, up to half of the
frames of the source were made twice.

## On the GPU

All filters but `pick_by` work on the GPU where there is one (decisions 0015 to 0017, and 0024).
`RenderSettings::gpu` switches that off, or makes it a must. To add a GPU version
to a filter:

1. Implement `GpuFilter` and return it from `Filter::gpu`. `GpuShader` and
   `GpuWork` have examples. `plugins/nl-means/src/shaders.rs` is a larger one.
2. Compare it with `render` in a test, with `check_gpu` from the testkit.

Video that Vulkan decodes goes to such filters without passing through main
memory. On the Radeon that saves 0.3 to 0.5 ms per 1080p frame.

The GPU's results may differ from the CPU's by one step, or by up to 4 of 65,535
in 16 bits after a curve.

A `convert` that changes colours needs 16 bytes per pixel in one piece. Vulkan lets
a GPU limit that to 128 MiB, which 4096x2160 exceeds: rendering fails there, and
`GpuUse::Off` helps. The same holds for the quality plugin,
for `eedi3` with a `most_reach` from 28 on in 4K, and for any `eedi3` in 8K. `find_motion` stays below that up to 7680x4320, but not with blocks
of 16 or 32 there. Desktop GPUs allow much more.

Tests skip this without a GPU. `REVONTULET_REQUIRE_GPU=1` makes them fail instead,
and `REVONTULET_SOFTWARE_GPU=1` lets them use Mesa's software driver, lavapipe.
`scripts/dev` has that driver and sets this. CI has neither.

## Speed

1080p 8-bit 4:2:0, one thread, milliseconds per frame, without the decoding:

| Filter | Time |
|---|---|
| `resize` to 854x480, Spline36 | 3 |
| `convert` to 10-bit 4:4:4 | 16 |
| `convert` to the matrix of BT.601 | 20 |
| `convert` to BT.2020 through light, 10 bits | 170 |
| `nl_means` with default settings | 1250 |

With decoding, on a Ryzen 9 7900X3D with 24 threads and a Radeon RX 6800 XT,
milliseconds per frame:

| 1080p H.264 with | CPU | GPU |
|---|---|---|
| no filter | 3.0 | 3.0 |
| `crop` to 800 rows | 3.0 | 2.7 |
| `resize` to 854x480, Spline36 | 3.1 | 2.8 |
| `resize` to 3840x2160, Spline36 | 3.9 | 3.0 |
| `convert` to 10-bit 4:4:4 | 3.1 | 2.9 |
| `convert` to the matrix of BT.601 | 3.1 | 2.9 |
| `convert` to BT.2020 through light, 10 bits | 7.6 | 3.0 |
| `crop`, 16 bits, `nl_means`, `resize`, 10 bits | 35.6 | 12.4 |

The same with the smoothing plugin:

| 1080p H.264 with | CPU | GPU |
|---|---|---|
| no filter | 3.6 | 3.1 |
| `remove_grain`, mode 2 | 11 | 3.0 |
| `temporal_median(1)`, then `repair`, mode 6 | 10 | 3.9 |
| `flux_smooth`, 7 and 7 | 6.4 | 2.9 |
| `temporal_median(2)` | 8.4 | 3.4 |
| `temporal_smooth`, default settings | 11 | 3.0 |
| `median(2)` | 31 | 3.0 |
| `median(7)` | 146 | 34 |
| `bilateral(1.5, 5)` | 47 | 3.5 |

And with the sharpening plugin:

| 1080p H.264 with | CPU | GPU |
|---|---|---|
| no filter | 3.0 | 3.0 |
| `contrast_adaptive_sharpen(0.5)` | 4.3 | 3.3 |
| `warp_sharp`, chroma with its own edges | 55 | 3.4 |
| the same with three narrow blurs | 39 | 3.4 |

`hdr_to_sdr` with `convert` before and after it, from 10 bits to 8, took 2.7 ms for a frame of 1080p
and 9.6 ms for one of 2160p on a Radeon RX 6800 XT, and 8 and 21 ms on an Arc A750.
Without a GPU it is slow: about 1 s for a frame of 1080p and each thread.
Starting in the middle of a clip took up to 3 GB of GPU memory in 2160p with 24 threads, whether it
looked at 24 or 120 frames before, and 2.2 GB with 4 threads.

And with the grain plugin:

| 1080p H.264 with | CPU | GPU |
|---|---|---|
| no filter | 2.9 | 3.0 |
| `add_grain`, on all planes | 3.1 | 2.8 |
| the same with correlations of 0.5 and `luma_scaling` | 9.4 | 2.9 |
| `deband`, default settings | 4.1 | 2.8 |

And with the edges plugin, default settings:

| 1080p H.264 with | CPU | GPU |
|---|---|---|
| no filter | 3.0 | 3.0 |
| `deblock` | 30 | 3.1 |
| `edge_mask` | 24 | 3.2 |
| `canny`, 8 and 1 | 39 | 4.5 |

And with the descale plugin, on the luma alone, over 480 frames, the best of three:

| 1080p H.264 to 720p with | CPU | GPU |
|---|---|---|
| no filter | 2.9 | 2.7 |
| `descale` with bilinear | 3.1 | 3.0 |
| `descale` with Lanczos and 3 taps | 3.1 | 3.1 |

And with the colour plugin, converting included:

| 1080p H.264 with | CPU | GPU |
|---|---|---|
| no filter | 3.2 | 2.9 |
| `tweak` | 3.3 | 3.1 |
| no filter, in 4:4:4 | 3.4 | 3.3 |
| `retinex`, default settings | 17 | 4.4 |
| no filter, in linear RGB floats | 5.4 | 3.4 |
| `tone_map` with Hable's curve | 8.3 | 3.9 |
| `retinex_rgb`, default settings | 44 | 9.9 |

And with the fields plugin, for each frame of the output:

| 1080p H.264 with | CPU | GPU |
|---|---|---|
| no filter | 2.8 | 2.8 |
| `bwdif`, one frame for each frame | 3.1 | 3.2 |
| `yadif`, one frame for each frame | 3.0 | 2.8 |
| `bwdif`, one frame for each field | 1.6 | 1.8 |
| `yadif`, one frame for each field | 1.9 | 1.8 |
| `tdeint`, one frame for each frame | 9.7 | 3.7 |
| `tdeint`, one frame for each field | 6.5 | 2.0 |
| `match_fields`, default settings | 2.9 | 3.2 |
| the same in mode 5, with all comb checks | 8.2 | 4.0 |
| `decimate`, default settings | 3.7 | 3.6 |
| `match_fields`, then `decimate` | 3.7 | 5.5 |

Of five decoded frames, `decimate` gives four. `match_fields` takes about 2 ms of the
GPU's time for each frame. The CPU only counts combs where it has to, and has many
threads, so on this machine it is faster at undoing telecine if nothing else runs.

And with `calculate`, for all planes:

| 1080p H.264 with | CPU | GPU |
|---|---|---|
| no filter | 3.0 | 2.9 |
| how much changed since the frame before, times 4 | 3.3 | 2.8 |
| edges after Sobel, from 8 samples around | 4.9 | 3.3 |

And with the doubling plugin:

| 1080p H.264 with | CPU | GPU |
|---|---|---|
| no filter | 3.3 | 3.3 |
| `sangnom` for one field | 8.9 | 3.8 |
| `sangnom` for twice the height | 29 | 6.7 |
| `eedi2` for one field | 31 | 4.5 |
| `eedi2` with `checks_corners` | 48 | 4.9 |
| `eedi2` for twice the height | 61 | 6.6 |
| `nnedi3` for one field | 8.8 | 4.3 |
| the same with both networks | 16 | 6.6 |
| the same without a prescreener | 98 | 9.3 |
| `nnedi3` for twice the height | 14 | 6.6 |
| the same with both networks, 256 neurons, 8 by 6 | 105 | 13 |
| `enlarge` to 2160p with `nnedi3` | 64 | 30 |
| `enlarge` to 2160p with `eedi2` | 215 | 37 |
| `enlarge` to 2160p with `sangnom` | 122 | 36 |

And with the motion plugin, for one frame before and after unless it says otherwise:

| 1080p H.264 with | CPU | GPU |
|---|---|---|
| no filter | 3.1 | 3.1 |
| `find_motion` and `degrain` | 90 | 8.4 |
| the same, without `overlap` | - | 6.2 |
| the same, blocks of 16 that share 8 | 54 | 11 |
| the same, blocks of 32 that share 16 | - | 20 |
| the same, blocks of 16, refined to 8 that share 4 | 115 | 14 |
| the same, in quarters of a sample | - | 14 |
| the same, three frames before and after | - | 21 |
| `find_motion` and `interpolate`, for each frame of twice as many | 84 | 6.1 |
| the same, blocks of 16 that share 8 | 80 | 7.2 |
| `find_motion` and `motion_blur` | 253 | 11 |
| the same, blocks of 16 that share 8 | - | 13 |
| `find_motion` and `motion_mask` | 37 | 4.9 |

The times of `eedi2` were taken on their own. Then no filter took 5.3 ms on the GPU. Some
hours before it was 3.9 ms, and `eedi2` took from 9 to 11.

And with the quality plugin. Each number has the decoding in it, a blur as the damage, and both
clips in linear RGB, which is all that "no filter" does:

| 1080p H.264 with | CPU | GPU |
|---|---|---|
| no filter | - | 5.6 |
| `ssimulacra2` | 75 | 13 |
| `butteraugli` | 177 | 16 |

On the Arc A750 below, the two take 13 and 17 ms.

The same clip on two cards, the best of three runs. The Arc is an Intel A750 with a processor
of 16 threads, and decodes with `ANV_DEBUG=video-decode`:

| 1080p H.264 with | Radeon RX 6800 XT | Arc A750 |
|---|---|---|
| no filter | 4.6 | 3.0 |
| `contrast_adaptive_sharpen` | 4.9 | 3.0 |
| `warp_sharp` | 4.4 | 3.2 |
| `add_grain` | 4.9 | 3.1 |
| `deband` | 4.8 | 3.0 |
| `deblock` | 4.5 | 3.4 |
| `canny` | 5.9 | 10.6 |
| `dct_filter` | 4.5 | 3.1 |
| `dfttest` | 23 | 23 |
| `sangnom` | 5.8 | 4.3 |
| `nnedi3` | 6.9 | 24 |
| `eedi2` | 5.6 | 5.3 |
| `find_motion` and `degrain` | 12 | 9.7 |
| `find_motion` and `interpolate`, for each new frame | 7.9 | 7.8 |
| `find_motion` and `motion_blur` | 17 | 16 |
| `bwdif` | 4.6 | 3.1 |
| undoing telecine | 7.0 | 6.3 |

`nnedi3` is faster since 2027-01-01, most of all on the Arc: see [QTGMC](#qtgmc).
`dfttest` is since 2027-01-02: on that Arc, a real clip went from 34 to 47 frames a second with 1
frame, and from 11 to 17 with 5.

The Radeon had a slow day: without a filter it takes 3 ms at other times. The last step of
`canny` is on the CPU, which has fewer threads next to the Arc.

Decoding is the limit in most of these. On that Radeon, `nl_means` with default
settings takes 12 ms per frame, uploading and downloading included. The 24
threads together take 43 ms.

Frames are made in parallel, so a machine with many cores hides much of this.
The curves (`powf`) and the patch comparisons are where time could be saved.
