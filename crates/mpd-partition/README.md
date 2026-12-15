# mpd-partition: a connection to one MPD partition

A small library on [`mpd_client`](https://crates.io/crates/mpd_client) (tokio) with
what [`mpd-follower`](../mpd-follower/README.md) and the shared server daemon's MPD
bridge ([`gst-snapcast-daemon`](../gst-snapcast-daemon/README.md), section "MPD")
both need:

| Item | What |
|---|---|
| `MpdAddress::parse` | MPD's `MPD_HOST` form: `host`, `host:port`, `[v6]:port`, a local socket's path, an optional `password@` in front |
| `MpdAddress::placeholder_host` | the host that replaces `<MPD>` in a `stream_uri` (`localhost` over a local socket) |
| `connect` | TCP or a local socket, with an optional password |
| `join` | switches to a partition; one that doesn't exist yet is waited for (MPD's `idle partition`) |
| `read_streams`, `parse_streams`, `parse_outputs` | the streams the outputs publish: MPD's `streams` command, or the `stream_*` attributes in `outputs` on a server without it (`docs/upstream/mpd-stream.md`) |
| `Backoff` | waits for reconnecting, 1 s doubling to 30 s |

**Licence: MIT OR Apache-2.0** (not this repository's GPL-3.0), like
[`mpd-stream-player`](../mpd-stream-player/README.md): it depends on no GPL crate of
ours, so MPD tools under other licences can use it (`docs/claude/mpd-design.md`,
decision 13). Not published.
