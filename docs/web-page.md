# The page in the browser

`revontulet-web` shows workflow files as a node graph. Each node is a step, and each connection a
clip. What the page saves are the files that [the guide to them](workflow-files.md) describes,
so both ways of working can be mixed.

```text
revontulet-web /srv/videos /srv/done
```

It is then at <http://127.0.0.1:8420/>. It sees the folders that you name and what is in them,
and nothing else of the machine. Videos have to hold all there is by themselves: playlists, such as
HLS and DASH, are refused, as they could lead anywhere. To open long videos faster the next time, it
keeps a list of their frames in `~/.cache/revontulet`. The videos have to be on the machine where it runs, which also
needs FFmpeg.

## Building a workflow

- Click a step in the list: it goes behind the selected node. Or drag it to where you want it, and
  connect it yourself.
- Drag from the dot on the right of a node to a dot on the left of another. The upper dot is the
  clip that a step changes, and those below are for other clips, such as the logo for `overlay`.
- Click a connection to take it away. Delete removes the selected node. The settings of a node also have
  a list for each of its connections, for working without a mouse.
- "Show the picture here" makes a frame as it is after the selected node. "Without this step" switches
  to the one before it, to compare them. HDR is shown as SDR there.
- Mistakes show below the graph, and the node that they are in turns red.

## Running it

"Run" puts the workflow as it is on the page into the list of jobs. One runs at a time. They go on
when you close the page, but not when `revontulet-web` ends; the list does not outlive it either.
Ctrl+C stops what runs and takes away the unfinished video, unless a filter needs more than 10 seconds
for its next frame.

## From another computer

```text
revontulet-web password
revontulet-web --listen 0.0.0.0 /srv/videos
```

The first line asks for a password, without which the page can be reached from its own machine only.
After a new password, start `revontulet-web` again.

Guesses take a second each, and every address gets one at a time. Behind a proxy on the same machine,
that needs its `X-Forwarded-For` header, which Caddy sends by itself.

The page speaks plain HTTP: whoever can listen on the network can read the password. At home that
may be fine. Over the internet, use a VPN, or a proxy such as Caddy or nginx that adds HTTPS and
passes the `Host` header on. Everybody with the password can read, and replace, the videos in the
folders.
