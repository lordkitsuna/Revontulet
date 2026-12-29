# 0007. Sources describe, readers decode

## Context

Decoders keep state, and some cannot move between threads. Filters must be pure
and run anywhere.

## Decision

`Source` holds what never changes: name, format and length. For each render the
engine starts one thread per source, which calls `Source::open` and uses the
`SourceReader` it returns. The reader need not be `Send`. The thread reads the
nearest wanted frame at or after its last one, and goes back only when there is
none.

## Consequences

Two renders of one clip decode it twice, but cannot disturb each other. A render
has one more thread for each source.
