# 0027. Settings and filters can grow

## Context

This adds to 0026. Filters will get more settings and plugins more filters, also
in versions that must not break a script. A setting may one day hold a clip, a
list or a callback.

## Decision

- Settings structs, and groups of settings inside them, derive only `Clone` and
  `Debug`, and `Default` where there is a sensible one. The same goes for enums
  that may later name something only known at run time: `GpuUse`, `Decoder`,
  `Messages`. Other enums of plain values may be `Copy`.
- Variants with named fields of enums for settings are `#[non_exhaustive]` and
  have a function that makes them, such as `ResizeKernel::lanczos(3)`.
- The traits with the filters are sealed: only `Clip` has them. A new filter is
  a minor change, though its name may clash with that of another plugin. Then
  `OtherExt::name(clip)` says which one is meant.

## Consequences

Filters take settings by reference. Changing a copy of some takes a `.clone()`.
Nobody else can implement `FiltersExt`. They write a trait of their own, as plugins do.
