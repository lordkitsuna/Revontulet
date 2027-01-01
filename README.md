<img src="crates/revontulet-web/src/assets/icon.svg" alt="A fox whose tail sweeps the northern lights into the sky" width="96">

# Revontulet

A Rust framework for scripted video processing, meant to replace VapourSynth.
Scripts and plugins are small Rust crates built against one public API.

**Status:** early. It decodes 4:2:0 H.264, HEVC, AV1 and VP9 on the GPU with
Vulkan Video, most other H.264, HEVC, AV1, VP9, VP8 and FFV1 on the CPU, and
everything else with your FFmpeg (version 6 or newer). It renders filter graphs
on all cores, writes Y4M, and encodes through your FFmpeg. Built-in filters cut,
join and rearrange frames and pictures, resize, convert bit depth and colours, blur,
change masks, and make samples by any formula. `plugins/nl-means` is a denoiser,
`plugins/smooth` has classic smoothing filters such as RemoveGrain,
`plugins/sharpen` has CAS and aWarpSharp2, `plugins/grain` adds grain and removes
banding, `plugins/edges` finds edges and removes those between blocks,
`plugins/descale` undoes an enlargement, `plugins/colour` changes colours, maps
tones and has Retinex, `plugins/fields` deinterlaces and undoes telecine,
`plugins/frequency` removes noise by its frequencies or by what blocks share, `plugins/motion` finds motion,
removes noise and blurs along it and makes frames in between, and `plugins/doubling` enlarges
and deinterlaces along edges with SangNom, nnedi3, EEDI2 and EEDI3. `plugins/quality` measures
how much a clip differs from another, with SSIMULACRA2, Butteraugli, XPSNR, SSIM and GMSD.
`plugins/networks` removes noise and blocks with the neural networks FFDNet and DPIR,
doubles the size with ArtCNN, makes frames in between with RIFE, and runs others from ONNX
files, such as those of waifu2x, Real-ESRGAN and Real-CUGAN. You download their weights. `revontulet-scripts` puts filters
of all these together: so far it has
QTGMC, the deinterlacer, and removes halos and ringing, and has masks for subtitles and
credits, an overlay and a crossfade. All of them work on the GPU if there is one, and on the
CPU otherwise. Only the last step of `canny` always runs on the CPU.

## A workflow file

No programming is needed for most jobs. This is `dvd.workflow`:

```text
open dvd.ts

match_fields
decimate
crop left=8 right=8
convert bits=10
nl_means strength=2
deband

save dvd.mkv codec=x265 quality=18
```

With Rust and FFmpeg installed,
`cargo install --git https://github.com/lordkitsuna/Revontulet revontulet-workflow`
makes the program, and `revontulet run dvd.workflow` does what the file says.
[The guide](docs/workflow-files.md) has the rest, and `revontulet steps` lists what there is.

## In the browser

`revontulet-web` shows the same files as a node graph, with pictures of each step and
the progress of what runs. `cargo install --git https://github.com/lordkitsuna/Revontulet revontulet-web`
makes it, `revontulet-web my-videos` starts it, and it is then at <http://127.0.0.1:8420/>.
[Its guide](docs/web-page.md) says how to reach it from elsewhere.

## A script

For all that files cannot say, there is Rust.

Make a new program with `cargo new myscript`, and in its folder run
`cargo add --git https://github.com/lordkitsuna/Revontulet revontulet`. This goes
into `src/main.rs`:

```rust
use revontulet::FiltersExt;
use revontulet::ResizeKernel;
use revontulet::Result;
use revontulet::WriteY4mExt;
use revontulet::source;

fn main() -> Result<()> {
    source::open("video.mkv")?
        .trim(240..)?
        .crop(.., 140..940)?
        .resize(1280, 536, ResizeKernel::Spline36)?
        .write_y4m(std::io::stdout())
}
```

`cargo run --release | x264 --demuxer y4m -o out.264 -` then encodes what it makes.
Some files do not say everything about their colours. A filter that needs to know it then says
what is missing, and `set_colour` states it.

Y4M holds neither sound nor the colour standard. FFmpeg can take the sound from the original, and
an HDR clip needs its colours stated again:

```sh
cargo run --release | ffmpeg -i - -i video.mkv -map 0:v -map 1:a -c:a copy -c:v libx265 \
  -vf setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc out.mkv
```

Leave out `-vf` and its text for other clips, or put theirs there, such as `bt709` three times.
After `trim`, the sound needs the same cut.

Filters of a plugin work the same way: add the crate, and import its trait, such as
`revontulet_grain::GrainExt`. `docs/filters.md` lists them all, and
`docs/writing-a-plugin.md` shows how to write one, and how workflow files get its steps.

## Development

It needs stable Rust 1.100 or newer, and FFmpeg for the tests. `AGENTS.md` lists the rules and the checks
to run, and `docs/decisions/` records why things are the way they are.
Without Rust installed, `scripts/dev cargo test --workspace` runs any command in
Docker instead.

## Reports wanted

Decoding on the GPU is tested on AMD cards with Mesa's RADV driver and on an Intel
Arc A750 with Mesa's ANV, which needs `ANV_DEBUG=video-decode`. That driver gets VP9 wrong now
and then, so the CPU decodes it there. With another GPU, please run
`cargo run --release -p revontulet --example check_decoding` and open an issue
with what it prints. It names the GPU and its driver, but no files of yours.

## How AI is used

The code is written by an AI agent (Claude) under the maintainer's direction.
No human has audited it yet.

## Licence

GPL-3.0-or-later, except `crates/revontulet-vulkan`, `crates/revontulet-demux` and
`testdata/streams`: they come from Foxden, which is GPL-3.0-only. The program as a whole is therefore
GPL-3.0-only for now. See `LICENSE`. `vendor/cros-codecs` has its own licence
(BSD-3-Clause). `docs/notices.md` has the notices of projects whose code some filters
follow.
