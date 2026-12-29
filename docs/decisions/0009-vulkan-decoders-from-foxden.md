# 0009. Vulkan decoders from Foxden

## Context

Foxden has tested Vulkan decoders for H.264, HEVC, AV1 and VP9, tied to encoding
and libplacebo.

## Decision

- `revontulet-vulkan` takes over Foxden's decoding files (commit b0d540c) without
  encoding, libplacebo and the capability listing. Opening a decoder says what
  the device lacks.
- Those files stay GPL-3.0-only, so the whole crate is.
- `vendor/cros-codecs` is cut down to the parsers in use and forbids unsafe code.
- The device cannot be shared between threads. Each source thread opens its own,
  so no lock is needed around the queues.
- `driver_quirks` is the one table of known driver faults. Every decoder asks it
  before it opens.

## Consequences

Building needs neither the Vulkan SDK nor libclang: the loader is opened at run
time. Fixes in Foxden's decoders have to be carried over by hand, both ways, until
the two projects share a crate.
