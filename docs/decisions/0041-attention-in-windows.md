# 0041. Attention in windows is found by following the file

## Context

Networks such as SCUNet, SwinIR and waifu2x's `swin_unet` let each sample look at all others in a
window. Their files do it with thousands of small steps, most of which only work out sizes.

## Decision

- If a file has steps that only attention needs, its steps are followed with a frame of a known
  size. Tables are worked out at once. For pictures, only how their sides lie is kept.
- What is left are a few operations. Two are new: attention in windows, which may be shifted, and
  normalising the planes of a sample.
- This is done with two different sizes. Both have to give the same, or the file is refused.
- A table that hides samples from each other is compared with what shifted windows that end at the
  edges would hide. Any other is refused.

## Consequences

Files count by what they compute, not by the order of their steps. Attention of other kinds is an
error, not a wrong picture. Opening such a file takes up to 2.5 seconds.
