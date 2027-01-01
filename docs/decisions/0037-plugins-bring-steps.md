# 0037. Plugins bring steps for workflow files

## Context

The steps of workflow files (0033) were generated from the filters in this repository. A plugin
from elsewhere worked in Rust scripts only.

## Decision

- A plugin has a function that gives a `Plugin`: its steps as data, each with a function that
  does it. These types are part of `revontulet-api`, so plugins still need nothing else.
- Plugins are compiled in, as 0001 says. `revontulet_workflow::run_program` and
  `revontulet_web::run_program` are the whole programs, and take the plugins to add.
- Loading compiled plugins at run time was rejected. It needs unsafe code, and Rust promises no
  stable layout between compilers.
- Files write `plugin.step`. A new step here can then never clash with one of a plugin.
- The host reads and checks the values from the description. It hands out only files that
  the user may use. A plugin is trusted code all the same.
- The steps are set once, at the start.

## Consequences

Users of plugins need Rust installed and a program of a few lines. The plugins in this
repository keep their generated steps and names.
