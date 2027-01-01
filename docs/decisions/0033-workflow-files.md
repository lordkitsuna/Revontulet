# 0033. Workflow files, and a program that runs them

## Context

0001 says that scripts are Rust only and that version 1 encodes no video. The
maintainer meant by it that the project stays in Rust, without Python or shell
scripts. A script still asks its users to program.

## Decision

This replaces both of those points of 0001.

- A workflow file is plain text with one step a line. `revontulet-workflow` reads
  it, and its program `revontulet` checks and runs it with all filters built in.
- A step works on the clip of the line above. `as` names a clip, and `use` goes
  back to one.
- The steps and their help are generated from the filters' code and comments by
  `scripts/gen-workflow-steps.py`. What does not fit is written by hand.
- `save` hands the video to the user's FFmpeg, with its colours and sound. FFmpeg
  stays a program that is run, never linked.
- An interface on the web is to edit the same model.

## Consequences

Rust remains for filters, for plugins from elsewhere, and for logic. The names of
filters and settings become part of a file format. Renaming one breaks files.
