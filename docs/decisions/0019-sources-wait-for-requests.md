# 0019. Sources wait for requests

## Context

Workers call `Filter::request` in parallel, so frame 7 can be wanted before
frame 6. A source that reads 7 at once has to go back for 6 later. A decoder
then starts at a keyframe again, and everything waits: up to half of the time of
a 1080p render was lost that way.

## Decision

This adds to 0007. Before a source leaves frames out or goes back, it waits for
all calls of `request` for outputs that are not later than the one that wants
the frame. Workers make such calls before anything else.

It does not wait for `request_more`, which may need a frame of the same source:
that would be a deadlock.

## Consequences

Scripts whose filters name their inputs in `request` never send a source back
without need. A filter that uses `request_more` still can. A slow `request`
holds up the source, so it should only name frames.
