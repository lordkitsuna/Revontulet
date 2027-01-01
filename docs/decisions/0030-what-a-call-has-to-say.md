# 0030. What a call has to say

## Context

Some settings did nothing in some calls, without a word. Which rows to fill in
was a setting with a default that hardly anybody wants. Scripts needed plugins
in the very version that `revontulet-scripts` uses, to name types of its settings.

## Decision

- What has no sensible default is an argument, such as the rows of
  `clip.nnedi3(rows, &settings)`. The rest is in the settings. A single number
  that says it all, as in `median(radius)`, stays an argument too.
- Two filters share settings only if all of them count in both. Where a filter
  takes those of another, such as `remove_shimmer` those of `qtgmc`, a value
  that would do nothing is an error. Whole groups of settings cannot be compared
  with the default: the documentation names those.
- `revontulet-scripts` re-exports the types of plugins that its functions and
  settings name, and what is needed to fill those in. What makes a `Motion`
  comes from its plugin.

## Consequences

A new major version of a plugin whose types are re-exported is one of
`revontulet-scripts` too. Calls are a little longer.
