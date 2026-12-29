# Revontulet

A Rust framework for scripted video processing, meant to replace VapourSynth.
Scripts and plugins are small Rust crates built against one public API.

**Status:** early. It opens video files with your FFmpeg (version 6 or newer),
renders filter graphs on all cores and writes Y4M. There are no built-in filters
yet.

## Development

It needs stable Rust 1.100 or newer, and FFmpeg for the tests. `AGENTS.md` lists the rules and the checks
to run, and `docs/decisions/` records why things are the way they are.
Without Rust installed, `scripts/dev cargo test --workspace` runs any command in
Docker instead.

## How AI is used

The code is written by an AI agent (Claude) under the maintainer's direction.
No human has audited it yet.

## Licence

GPL-3.0-or-later, except `crates/revontulet-vulkan`, `crates/revontulet-demux` and
`testdata/streams`: they come from Foxden, which is GPL-3.0-only. The program as a whole is therefore
GPL-3.0-only for now. See `LICENSE`. `vendor/cros-codecs` has its own licence
(BSD-3-Clause).
