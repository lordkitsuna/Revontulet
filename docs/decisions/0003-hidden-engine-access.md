# 0003. How the engine reaches into the API crate

## Context

`Clip`, `Requests` and `Inputs` live in `revontulet-api`, but the engine, in
another crate, must read a clip's filter and fill in its inputs. Rust has no
way to share an item with one chosen crate. A Cargo feature would not help: it
is switched on for every crate in a build.

## Decision

`revontulet-api` has one module for this, `internals`, marked `#[doc(hidden)]`.
Only `revontulet-engine` and `revontulet-testkit` use it. No other public item
mentions a type from it.

## Consequences

The module may change at any time, and `cargo semver-checks` ignores it. A
plugin could still use it on purpose; the plugin guide must say that this is
unsupported.
