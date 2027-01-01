# 0026. What may grow after 1.0

## Context

After 1.0 a script must keep compiling with every later 1.x version. Error
variants could not get more fields, and names in errors had to be known when the
program was compiled, which a layer for another language cannot offer.

## Decision

- Every variant of `Error` with named fields is `#[non_exhaustive]`. Other crates make
  errors through functions such as `Error::invalid_argument`.
- Names in errors are `Cow<'static, str>`. `Filter::name` and `Source::name`
  return `&str`.
- `FrameProperties::hdr` holds everything an HDR video says about its
  brightness. A filter that makes SDR clears it whole, so that data added later,
  such as for HDR10+, does not stay by mistake.
- Traits that others implement only ever get methods with a default.

## Consequences

Patterns need `..`, and a name is compared in a guard: `{ filter, .. } if filter
== "blur"`. Code that built errors by hand has to change once, now.
