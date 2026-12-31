# 0023. One crate holds what is put together from plugins

## Context

VapourSynth's users share scripts such as QTGMC: long chains of filters from several plugins.
Plugins here depend on `revontulet-api` alone, and copy what they share (decision 0018), so none
of them can hold such a chain.

## Decision

- `crates/revontulet-scripts` holds these chains. It may depend on `revontulet-api`,
  `revontulet-filters` and every crate in `plugins/`. No other crate depends on it.
- It has no filter and no shader of its own. What a chain lacks goes into the built-in filters or
  a plugin.
- `scripts/check_layers.py` checks the dependencies. The rule for plugins stays as it is.
- Only collections with a licence that fits are followed. Many have none.

## Consequences

A change to a plugin can break this crate, but both are in one repository, so its tests show it.
Users of one chain build all plugins that the crate needs. Chains cannot reach into a plugin, so
some steps are a little slower than one shader that does them all.
