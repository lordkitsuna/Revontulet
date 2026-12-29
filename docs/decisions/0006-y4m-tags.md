# 0006. What Y4M output says and refuses

## Context

Y4M describes only part of what our frames carry, and the spec asks for an error
instead of a silent conversion.

## Decision

Samples and timing must be held exactly: float samples, RGB and clips without a
constant frame rate are errors. So is a field order, colour range or chroma
location that changes on the way, because there is one header.

Properties without a place in the format, such as primaries and HDR data, are
left out, as documented. An unknown chroma location in 8-bit 4:2:0 is written as
`C420jpeg`, which readers assume anyway. Above 8 bits the format has no location.
Tags are spelled as FFmpeg does.

`write_y4m` is an extension trait in `revontulet`, because `Clip` lives in a
crate that must not depend on the engine.

## Consequences

Scripts import `WriteY4mExt`. They must pass the colour description to the
encoder themselves.
