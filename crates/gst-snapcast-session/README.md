# gst-snapcast-session: a media file as a Snapcast session

A small tool that plays one file or URI into a stream of the user's shared Snapcast
server ([`gst-snapcast-daemon`](../gst-snapcast-daemon/README.md), through a built-in
`snapsink mode=shared`) and obeys the stream's player commands (`Stream.Control`: play,
pause, seek, stop). Renderers that join the stream play the item in sync; a Pause or
Seek from any of them acts on all.

**Who needs it:** nobody directly. The daemon starts one per session when a media
server asks for it (`OpenSession`; dms does). Developers of media servers read
[docs/session-sender.md](../../docs/session-sender.md): the line protocol, the
control path, and how it could be replaced.

## Command line

```sh
gst-snapcast-session [--paused] [--idle-exit SECS] [--pause-exit SECS] \
    [--unheard-pause SECS] [--port PORT] [--control-port PORT] [--item-url URL] \
    <file or URI> [stream]
```

| Option | Default | What |
|---|---|---|
| `--paused` | off | preroll, then wait for `play` |
| `--idle-exit SECS` | 120 | exit when the session hasn't played for that long (ended, or never started); `0`: never |
| `--pause-exit SECS` | 1800 | exit when it has been paused for that long; `0`: a pause counts as idle |
| `--unheard-pause SECS` | 5 | pause when nobody has listened for that long, then close after `--idle-exit`; a listener or `play` afterwards starts it again at the beginning; `0`: play on to nobody |
| `--port`, `--control-port` | 1704, port + 1 | the Snapcast stream port and JSON-RPC port |
| `--item-url URL` | none | the item's own URL, published as the stream's metadata `url`, so a renderer moved onto the stream can show the item (the redirect) |
| `<file or URI>` | | what to play |
| `stream` | `default` | the Snapcast stream's name |

## Line protocol (version 1)

stdout carries only protocol lines; stderr is free text for people. The first line is
always `snapcast-session 1`; then `ready <stream>`, `ended`, `unheard`,
`closing <reason>`, `error <text>`. Readers ignore words they don't know. When stdin
or stdout closes, the session ends. Full description: the crate docs
(`src/main.rs`) and [docs/session-sender.md](../../docs/session-sender.md).

Exit status: 0 after `closing`, 1 after `error`, 2 for bad arguments.
