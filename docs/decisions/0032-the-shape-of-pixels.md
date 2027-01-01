# 0032. The shape of pixels

## Context

Pixels on a DVD are not square. Frames did not say so, and an encoder that got a
DVD from a script made a picture of wrong proportions.

## Decision

- `FrameProperties::pixel_aspect` is the width of a pixel for its height. Sources
  fill it in. As with FFmpeg, the container counts before the video. Y4M output
  states it, which adds to 0006.
- A filter that changes the size calls `scale_pixels`, so that the picture keeps
  its proportions. To get square pixels, resize to the size that is shown.
- Pixels within 2 % of square become square, and otherwise a change of less than
  2 % is taken for a rounded size. Otherwise a script that rounds to multiples of 16 would
  have players stretch the picture a little.
- Unknown is not square, but Y4M may mix both, as readers take them alike.

## Consequences

Plugins that change the size and do not call it pass on a wrong shape.
What the video itself says is read from H.264 and HEVC, but not from AV1.
