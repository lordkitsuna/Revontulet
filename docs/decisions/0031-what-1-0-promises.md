# 0031. What 1.0 promises

## Context

Version numbers promise that scripts and plugins keep compiling. Only
`revontulet-api` was checked for that, while scripts use many crates.

## Decision

- The promise covers `revontulet-api`, `revontulet`, `revontulet-filters`,
  `revontulet-source`, `revontulet-scripts`, `revontulet-testkit` and everything
  in `plugins/`. `cargo semver-checks` runs for all of them.
- It does not cover `revontulet-engine`, `revontulet-demux`, `revontulet-vulkan`
  and `internals`. The source crate uses `internals` too, which replaces that
  part of 0003. None of their types appear in what is promised.
- All crates have one version and are released together. If they are published,
  they need each other in exactly that version, because of `internals`.
- `naga` decides which shaders are valid. An upgrade that refuses one that worked
  counts as a break.
- General names, such as `Read`, got longer ones before that, as scripts import
  them beside those of plugins.
- Samples may change in a minor version, if the notes say so.

## Consequences

A break in any plugin here raises the version of all.
