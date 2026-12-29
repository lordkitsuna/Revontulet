# Revontulet

A Rust framework for scripted video processing, meant to replace VapourSynth.
Scripts and plugins are small Rust crates built against one public API.

**Status:** just started. Nothing here is usable yet.

## Development

It needs stable Rust 1.100 or newer. `AGENTS.md` lists the rules and the checks
to run, and `docs/decisions/` records why things are the way they are.
Without Rust installed, `scripts/dev cargo test --workspace` runs any command in
Docker instead.

## How AI is used

The code is written by an AI agent (Claude) under the maintainer's direction.
No human has audited it yet.

## Licence

GPL-3.0-or-later. See `LICENSE`.
