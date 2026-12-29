# 0005. One lock, counted jobs and an ordered output

## Context

The engine must not deadlock, leak or give output that depends on timing.
Stability comes before speed.

## Decision

- All scheduling state sits behind one mutex. No filter runs while it is held.
- An output is an ordered list of frame numbers. Finished frames and errors are
  handed out in that order; of several failed inputs, the first requested wins.
- At most twice as many output frames as threads are in flight. Starting one
  counts live bytes plus the output frame of each unfinished one, and first
  evicts cached frames. One is always allowed.
- A panic is recorded in the clip and ends the render at once. It is the one
  error that may come before good frames.
- `loom`, used only in tests with `--cfg loom`, tries the possible thread
  orders. Ordinary tests rarely hit such bugs, and the standard library has no
  equivalent.

## Consequences

The lock could limit very cheap filters on many threads. Measure before
splitting it. Lookahead takes precedence over the cache, so a small budget can
make temporal filters repeat work.
