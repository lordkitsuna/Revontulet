# 0018. Plugins carry their own helpers

## Context

Many filters need the same few hundred lines that run a rule for each sample on
the CPU and the GPU. A helper crate for plugins would hold them once.

## Decision

The maintainer chose against it. Decision 0014 stands: plugins use
`revontulet-api` alone. A plugin that needs such code has its own copy, also in
this repository.

## Consequences

An update to a shared helper can never break plugins, whoever wrote them: only
the public API can. A fix to copied code has to be made in every copy in
`plugins/`. This is an exception to "share logic" in `STYLE.md`.
