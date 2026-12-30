# 0020. Motion is searched in rounds

## Context

MVTools finds the motion of a block by trying the vectors of the blocks left of it
and above it first. So blocks depend on each other, one after the other. A GPU is
only fast if it can search for all of them at once.

## Decision

The search is our own. It goes from small versions of the picture to the full one. In
each, all blocks start from what the smaller one gave, and then try the vectors that
their neighbours had after the round before, a few times over. Everything is added up in
whole numbers.

Motion is a type of the plugin, which holds an ordinary clip of floats for each
direction: one sample for each block. The public API does not change.

## Consequences

The CPU and the GPU find exactly the same vectors, and tests check that. They are not
those of MVTools, so tests cannot compare them. Scripts to compare the results instead
need VapourSynth and are not in this repository; `docs/filters.md` has what was
measured. Other plugins cannot use motion unless they depend on this one.
