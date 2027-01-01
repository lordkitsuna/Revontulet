# 0028. At most three planes

## Context

Many filters take numbers for three planes, as in `[f32; 3]`. A fourth plane for
transparency would break all of them after 1.0. Lists of any length would allow
it, but every script would have to get their length right.

## Decision

A frame never has more than three planes. Transparency is a clip of its own, grey
and of the same size and length, such as the mask that `merge` takes. Arrays of
three stay in the API.

## Consequences

Sources leave transparency out today. One that offers it later does so as a
second clip. Filters that should change both are called twice.
