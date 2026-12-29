# 0004. Catching panics of filters

## Context

`STYLE.md` bans `catch_unwind`. But filters are written by others, and a broken
one must give an error naming the filter and frame, not take the program down.

## Decision

`revontulet-engine` calls filters through one function,
`filter_call::guarded`, which catches panics. It is the only place that may,
marked with `#[expect(clippy::disallowed_methods)]`.

## Consequences

A filter's own state may be damaged after a panic, so the scheduler must refuse
to use that graph again. Scripts must keep Rust's default `panic = "unwind"`:
with `abort` nothing can be caught.
