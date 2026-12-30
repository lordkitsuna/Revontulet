# 0021. Formulas are Rust values

## Context

Most VapourSynth scripts are full of `Expr`: a text such as `x y - abs 4 *` that makes
each sample from others. The texts are hard to read, and mistakes in them
show late.

## Decision

`calculate` takes formulas that are built with Rust's own operators:
`(Formula::clip(0) - Formula::clip(1)).abs() * 4.0`. There is no parser for texts.

Samples are numbers from 0 to 255 in all formats, U and V around 128. Integers of more
bits are divided by a power of two, so 16, 235 and 128 mean the same in each. Floats have
no limited range (0014), so black is 0 there.

What a GPU leaves open, such as dividing by 0, has a fixed result, unless
a step gets infinite.

A formula becomes a list of steps. The GPU gets a shader made from it, and the CPU
makes each step for some samples at once.

## Consequences

The compiler finds mistakes in formulas. Texts of old scripts have to be written anew;
`docs/filters.md` has a table for that. Formulas in full range reach 255.75 in 10 bits.

