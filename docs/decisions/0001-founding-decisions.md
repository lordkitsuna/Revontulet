# 0001. Founding decisions

## Context

VapourSynth's users need a replacement that is stable and maintainable. These
choices were made by the maintainer before any code was written.

## Decision

- Rust throughout, on stable Rust. Stability and maintainability come before
  speed.
- Scripts are Rust only. VapourSynth plugins are not supported.
- Plugins are source crates compiled into the script. They use only the public
  API.
- Decoders are tried in this order: Vulkan Video, Rust on the CPU, FFmpeg.
  FFmpeg is installed by the user and run as a program, never linked.
- Linux first; Windows once the core is stable.
- New code is GPL-3.0-or-later. Files copied from Foxden stay GPL-3.0-only, so
  the combined program is too. Shared plugins need a GPL-3.0-compatible licence.
- Version 1 has no audio, graphical editor, video encoding or GPU filters.

## Consequences

Existing filters must be rebuilt. Everything below the public API can change
without touching a script or plugin.
