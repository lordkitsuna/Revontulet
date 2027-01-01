# 0034. A page in the browser for workflow files

## Context

Workflow files (0033) need no programming, but a text editor and a terminal.
Videos are often on another machine.

## Decision

- `revontulet-web` is a program of its own, so that its dependencies reach neither
  scripts nor plugins: `axum` and `tokio` answer, `maud` writes HTML, and `argon2`
  hashes the password. The maintainer approved these four.
- The workflow's text is the only state. The page sends it with what the user did
  and gets it back, changed and drawn. Where boxes lie is a comment in the file.
- The server draws. One script of our own, without a framework,
  does the dragging.
- Without a password, it answers this machine only. It uses the named folders and
  nothing else, and only its own pages may send it anything.
- One job runs at a time, since each uses the whole machine.

## Consequences

Every filter appears on the page as soon as its step exists. There is one password,
not accounts. HTTPS is left to a proxy or VPN. Jobs are lost when the program ends.
`run` and `check` now take the folders, hence 0.5.0.
