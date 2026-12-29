# mpd-stream-player: play the stream an MPD output publishes

A small library for MPD clients that want to play the partition's audio themselves:
the [follower](../mpd-follower/README.md), and rmpc's local playback (our fork,
`mpd/rmpc`, branch `aanno/local-playback`). It holds
the parts every such client needs, and no MPD library:

- **The play rule** (`wanted`): `stop` plays nothing, `play` plays, `pause` keeps a
  Snapcast stream running (the server sends silence) and tears any other stream down.
- **The choice of stream** (`choose`): an enabled Snapcast stream first, then any other
  enabled stream, then a fallback URL. `choose_playable` leaves Snapcast out for a
  client without `snapsrc` (`snapcast_supported`), so that it plays the httpd stream
  instead of failing on the Snapcast one.
- **The host placeholder** (`resolve`): `<MPD>` in a `stream_uri` becomes the host the
  client reached MPD at; IPv6 in brackets.
- **The player** (`Player`): a `playbin` per endpoint, rebuilt only when the endpoint
  changes. Snapcast streams get the room's `host-id`, `display-name`, `client-name`
  and `latency-ms` on `snapsrc` (by property name, in `source-setup`), and
  `session-control=false`: the player follows MPD and never acts on the group (with
  session control, joining a paused stream would resume it). Events
  (`Playing`, `Ended`, snapsrc's `Session` messages) come through a callback and carry
  a generation, so late events of a replaced pipeline are told apart.

The client reads the partition's state (`status`) and its streams (`streams`, or the
`stream_*` attributes in `outputs`) itself and calls `Player::update` whenever MPD
reports a change. See `crates/mpd-follower/src/lib.rs` for a complete client.

Licence: MIT OR Apache-2.0, so MPD clients can use it under their own licences
(decision 13 in [docs/claude/mpd-design.md](../../docs/claude/mpd-design.md)). It
depends on gstreamer-rs only; `snapsrc` (GPL) is found at runtime as an installed
GStreamer plugin through its `snapcast-tcp://` URI handler, never linked.

Tests: `cargo test -p mpd-stream-player` (the rule, the choice, the placeholder, and
the player against a small HTTP server streaming WAV as MPD's httpd output does).
