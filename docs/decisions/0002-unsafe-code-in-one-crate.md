# 0002. Unsafe code in one crate

## Context

The shared lints forbid unsafe code in the whole workspace, and a crate cannot
loosen `forbid`. Vulkan decoding cannot be written without unsafe code.

## Decision

The workspace sets `unsafe_code = "deny"`. Every crate except
`revontulet-vulkan` has `#![forbid(unsafe_code)]`. In `revontulet-vulkan` one
module may allow it. Hand-written SIMD, if profiling ever justifies it, gets a
crate of its own under the same rule.

## Consequences

`scripts/check_layers.py` fails when a crate lacks the attribute.
`standards.toml` records the different lint level and every approved use.
