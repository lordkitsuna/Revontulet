# 0040. Formulas in workflow files

## Context

0021 made formulas Rust values, without a language of their own. Workflow files (0033)
came later, and had no way to calculate with clips: all that `Expr` does in VapourSynth
still asked their users to program.

## Decision

- The step `formula` takes a text such as `(film + clean) / 2`. The maintainer approved this.
  0021 still holds for Rust.
- It is written as in school, not in reverse order as in `Expr`. Clips go by the names
  that `as` gave, and `clip` is the one above.
- It only says what `Formula` can do, and becomes one. There are no variables, loops or
  functions of one's own: that is what Rust is for.
- A word that is both a clip and a part of the language is an error, so new words never
  change what an old file does in silence.
- In the browser, names in a formula are wires. The file does not list them twice.

## Consequences

The language is part of the file format: it can grow, but what works has to stay. Long
or deep formulas are refused.
