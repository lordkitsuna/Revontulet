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

## The rules

- A step changes the clip of the line above it. Settings are `name=value`. What is left out has
  a default, which `help` shows.
- Settings that a step cannot do without also work without their name, in order: `resize 1280 720`.
- `#` starts a comment. A value with spaces needs quotes: `open "my film.mkv"`.
- Names of files count from the folder that the workflow file is in.
- Several values have commas between them: `remove_grain 2,0`. A range is `0.2..0.5`.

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

A file may have several `save` lines. They run one after another.

## Sound

`save` copies the sound of the opened file. After `trim`, `join` and `reverse`, or if the clip is
not as long as the file any more, it no longer fits, and `save` asks for `audio=none` or
for a file with the right sound.

## HDR to SDR

`hdr_to_sdr` works on RGB in floats, so convert before and after it:

```text
open film-hdr.mkv
resize 1920 1080
convert bits=float layout=rgb
hdr_to_sdr
convert bits=10 layout=yuv420 matrix=bt709 range=limited chroma_location=left
save film-sdr.mkv codec=x265
```

## What it refuses

`save` does not lower quality in silence. If an encoder cannot hold the clip's bits or colours,
or its interlaced frames, it says which line to add. Subtitles, chapters and attached fonts are
not copied. HDR10 keeps what the file says about its screen and brightness, with `x265` and
`av1`; HDR10+ and Dolby Vision are not read.

## What files cannot say yet

These still need Rust: filters that follow motion, neural networks, formulas for samples, `blur`, filling rows
with `nnedi3` and its like, measuring quality, and settings that hold settings of their own, such as
`qtgmc`'s noise.

## For developers

Most steps come from the filters' code and comments. After a change there, run
`scripts/gen-workflow-steps.py`, which also lists what it had to leave out. The others are in
`crates/revontulet-workflow/src/steps/by_hand.rs`.
