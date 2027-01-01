# 0029. Names of settings

## Context

The same thing had several names, and one name meant different things. After 1.0
a name cannot change.

## Decision

- `guide` is a clip that is looked at in place of the filtered one. `original` is the clip before
  a filter, and `fallback` the one that gives samples where a filter makes none.
- `radius` is how far to look in samples, and `frames` how many frames to each side.
- Differences are in steps of 8-bit video. `threshold` is the one from which something counts,
  and `most_…` a limit. Shares of a hundred end in `_percent`.
- `chroma_…` is the same setting for U and V. Where each plane has its own, it is
  one setting with three numbers.
- Types are named after their filter if another could have one of that name.
- Two numbers between which something fades are a range: `80.0..128.0`.
- An optional clip is a setting, not a second method.

What a setting is called in the original is in `docs/filters.md`.

## Consequences

Who knows one filter can guess the settings of the next. Scripts for 0.1 need changes.
