# 0014. Conventions of filters

## Context

The first filters set the example for every plugin: how they treat missing colour
properties, floats and times.

## Decision

- A colour property that is needed but not stated is an error that names it.
  `set_colour` states it. 4:2:2 without a chroma location counts as left, since
  the standards give it no other place.
- Floats are 0 for black and 1 for white, U and V around 0, always full range.
- `convert` follows the curves of ITU-T H.273. It refuses to go between HDR and
  other curves, because that takes tone mapping.
- Filters that would mix the rows of a frame known to be interlaced refuse it.
- `splice` counts time anew. `trim` keeps the times.
- `Frame::with_properties` is new in the API: another label for the same samples,
  without a copy.
- Plugins of this repository live in `plugins/` and may use `revontulet-api`
  alone, plus the testkit for tests.

## Consequences

Some files need `set_colour` first. Results do not depend on guesses. Resizing
works on stored values, not on light.
