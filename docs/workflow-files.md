# Workflow files

A workflow file says what to do with a video, one step a line, from top to bottom. No
programming is needed.

```text
# A film DVD back to 24 frames a second, cleaned
open dvd.ts

match_fields
decimate
crop left=8 right=8
convert bits=10
nl_means strength=2
deband

save dvd.mkv codec=x265 quality=18
```

`revontulet run dvd.workflow` does that. With Rust installed, this makes the program:
`cargo install --git https://github.com/lordkitsuna/Revontulet revontulet-workflow`.
Saving needs FFmpeg.

| Command | What it does |
|---|---|
| `revontulet run FILE` | Does what the file says |
| `revontulet check FILE` | Looks for mistakes, without saving anything |
| `revontulet steps` | Lists all steps |
| `revontulet help STEP` | Explains a step and its settings |
| `revontulet gpus` | Lists the GPUs, and says which one is in use |

With several GPUs, the variable `REVONTULET_GPU` chooses one, by its number in that list or by a
part of its name: `REVONTULET_GPU=arc revontulet run dvd.workflow`.

## The rules

- A step changes the clip of the line above it. Settings are `name=value`. What is left out has
  a default, which `help` shows.
- Settings that a step cannot do without also work without their name, in order: `resize 1280 720`.
- `#` starts a comment. A value with spaces needs quotes: `open "my film.mkv"`.
- Names of files count from the folder that the workflow file is in.
- Several values have commas between them: `remove_grain 2,0`. A range is `0.2..0.5`.

## Steps of plugins

A step of a plugin has the plugin's name before its own, such as `mix.mix_with_next`. The program
has to be built with the plugin, which takes a few lines:
`docs/writing-a-plugin.md` shows them. `revontulet steps` lists such steps last.

## Several clips

`as` gives the clip above a name. `use` goes back to it (`use none` starts without a clip), and settings that take a clip take that
name:

```text
open logo.png
as logo

open film.mkv
overlay logo column=40 row=40
save film-with-logo.mkv
```

The picture stays for the whole clip and gets its format. Its transparency is not read. A second
picture can say how much of it shows, white for all: `overlay logo mask=shape`.
`ffmpeg -i logo.png -vf alphaextract shape.png` makes one from a transparent picture.

A file may have several `save` lines. They run one after another.

## Some frames only

`replace_frames` takes some frames from another clip, such as from a stronger filter for one scene or
from a better copy. The first frame is 0, and `20..40` leaves frame 40 out, as `trim` does:

```text
open film.mkv
as film
remove_shimmer
as steady
use film
replace_frames steady 120..180,300
save out.mkv
```

`remove_shimmer` runs for these 61 frames alone. `remove_frames 57,80..90` leaves frames out, and
`freeze_frames 57 show=56` shows another one in their place.

## Formulas

`formula` makes each sample by a formula, from the clip above and from others by their names:

```text
open film.mkv
as film
dfttest
as clean

# Half of what was removed comes back
formula "(film + clean) / 2"

# Brighter where the picture is dark, in the first plane only
formula "if(clip < 64, clip * 1.1, clip)" planes=first
save out.mkv
```

Samples are numbers from 0 to 255 for all numbers of bits, and U and V are around 128. `clip` is the
clip above. `film[-1, 0]` is the sample to the left, and `film[0, 0, -1]` that of the frame before.
`revontulet help formula` has all the rest. Other clips need the same size and planes; a picture
stays for the whole clip.

## Sound

`save` copies the sound of the opened file. After `trim`, `join`,
`reverse` and `remove_frames`, or if the clip is not as long as the file any more, it no longer fits, and `save` asks for `audio=none` or
for a file with the right sound.

## HDR to SDR

`hdr_to_sdr` works on RGB in floats, so convert before and after it:

```text
open film-hdr.mkv
resize 1920 1080
convert bits=float layout=rgb
hdr_to_sdr
convert bits=10 layout=yuv420 matrix=bt709
save film-sdr.mkv codec=x265
```

## Motion, networks and settings with settings

- Steps such as `degrain`, `interpolate` and `motion_blur` look for motion by themselves. In a noisy film
  they find it better in a calmer copy: blur one, and say where to search:

```text
open film.mkv
as film
blur gaussian:1.5 gaussian:1.5
as calm
use film
degrain search_in=calm
save out.mkv
```

- `interpolate` doubles the frame rate. `interpolate rate=60` makes it 60.
- `ffdnet`, `dpir` and `artcnn` need a file with what the network has learned. `revontulet help ffdnet`
  names it. `ffdnet` and `dpir` take RGB in floats, so `convert layout=rgb bits=float` goes before.
  `artcnn` takes the brightness alone, in floats, which `plane 0` gives. A file can have 8 such steps.
- `run_network model.onnx` runs any network from an ONNX file, such as those of waifu2x. Most take RGB in
  floats too.
- `rife rife_v4.6.onnx` doubles the frame rate with the network RIFE, which takes RGB in floats.
  `rate=60` makes it 60.
- A setting can be a word with numbers: `blur gaussian:1.5 gaussian:1.5`.
- Others are `dfttest rule=threshold sigma=0:2,0.5:8,1:12`, which is stronger for finer details, and
  `hdr_to_sdr curve=mobius:0.3 brightness=fixed:1000`. `revontulet help hdr_to_sdr` lists them all.
- A setting can have settings: `deband detail_most_bend=2` turns `detail` on and sets that part of it.

## What it refuses

`save` does not lower quality in silence. If an encoder cannot hold the clip's bits or colours,
or its interlaced frames, it says which line to add. Subtitles, chapters and attached fonts are
not copied. HDR10 keeps what the file says about its screen and brightness, with `x265` and
`av1`; HDR10+ and Dolby Vision are not read.

## How good is the result?

```text
revontulet compare small.mkv original.mkv
revontulet compare small.mkv original.mkv every=10
```

This measures how much the first video differs from the second, with the means, the worst twentieth
of the frames, and the number of the worst one. The second line looks at each tenth frame only, which
is enough for long films.

- SSIMULACRA2 and Butteraugli judge as eyes do. XPSNR, in dB, is for comparing encodes of one video.
- Both need the same size and number of frames. If the workflow crops or cuts, save the clip from
  before the encoding too, with `codec=ffv1`, and compare with that.
- Bits and ways to store colours can differ. What a file does not say about its colours is taken
  from the original, or else for the usual.
- HDR has XPSNR only, and an original in RGB only the first two.
- Frames are compared by their number. FFmpeg's `xpsnr` goes by their time, and so compares each
  with its neighbour if one file starts a frame later.

## What files cannot say yet

These still need Rust: loops and functions, choosing fields or frames one by one, filters of your
own along motion or in linear light, and a few settings of settings, such as how `qtgmc` finds noise.

## For developers

Most steps come from the filters' code and comments. After a change there, run
`scripts/gen-workflow-steps.py`, which also lists what it had to leave out. The others are in
`crates/revontulet-workflow/src/steps/by_hand.rs`.
