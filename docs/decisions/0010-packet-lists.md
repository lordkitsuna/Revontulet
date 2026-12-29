# 0010. Packet lists instead of reading in order

## Context

Foxden's Matroska and MP4 readers hand out packets in file order and seek by
time. Scripts ask for frames by number, so every packet's place and time is
needed before the first frame.

## Decision

- `revontulet-demux` lists the place, size, time and keyframe mark of every
  packet of the first video track, then reads any packet directly. It reads
  headers only, not picture data.
- It takes Foxden's box and element parsing (commit b0d540c), so the crate is
  GPL-3.0-only. The probing and packet queues stay behind.
- It refuses, with a reason, what would complicate that list: fragmented MP4,
  compressed or encrypted tracks, several frames in a block, several edits,
  edits that hide frames, and cropping by the container. FFmpeg reads those.

## Consequences

Seeking is a lookup, and the list can be tested against ffprobe packet by packet.
Opening a large Matroska file means visiting every block once, so the list has to
be cached. No zlib dependency is needed.
