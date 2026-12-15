# Draft: RFC to MusicPlayerDaemon/MPD, "Let outputs publish their stream, so clients can play it"

For discussion with the user first; the user writes and posts the final text (a
feature request issue or a GitHub Discussion, before any pull request). Design
background: `docs/claude/mpd-design.md` (Spec A), `docs/gstreamer-plugins/mpd-snapcast.md`
(rounds 2 and 3, phase 2). The implementation: branch `aanno/stream-attributes` in
the fork `aanno/MPD` (submodule `mpd/MPD`), four commits on `master` (6c78945fb):

| Commit | Subject |
|---|---|
| b5f0825f2 | output/httpd: publish the attributes "stream_uri" and "stream_mime" |
| f1cfe13a9 | output/snapcast: publish the attributes "stream_uri" and "stream_mime" |
| e0b3f19e4 | command/output: refuse "outputset" on the reserved "stream_*" attributes |
| e0a875356 | command: add "streams" |

Built with `--werror`; the test suite passes (28 tests, one new: `TestOutput`, the
URI builder); tried by hand with two httpd outputs (TCP and a local socket), a
snapcast output and two partitions. The manual builds with Sphinx 8.1 with the same
10 warnings as `master` (none new), and the new anchors and links resolve. Not
checked: GCC 12 and clang 14 (only GCC 14 here).

The text below the line is the draft. The notes for our discussion are at the end.

---

## Let outputs publish their stream, so clients can play it

### The problem

The httpd and snapcast outputs serve a stream that clients could play themselves: a
"listen here" button in a client, a web client playing along, a small program that
plays the stream on another machine whenever MPD plays. Today none of them can find
the stream: MPD doesn't say where it is. So every such client asks its user for the
URL, and keeps it in its own configuration:

- myMPD's local playback plays (and proxies) the httpd stream in the browser
  (https://github.com/jcorporation/myMPD/discussions/1233);
- O!MPD was asked to play the httpd stream in the browser
  (https://github.com/ArturSierzant/OMPD/issues/48), MMC4W added httpd playback
  (https://github.com/MusicPlayerDaemon/MPD/discussions/1966);
- mpd-remote-streamer: "you must know the IP address of a running MPD server that is
  configured to output to an HTTP streaming server"
  (https://github.com/fictionic/mpd-remote-streamer).

With partitions it gets worse: each partition can have its own httpd or snapcast
output, and a client has no way to tell which stream belongs to which partition.

This doesn't change how MPD works: MPD stays the player, the queue and the state
stay on the server. A client that plays the stream is just one more listener of an
output MPD already has.

### The proposal

**1. Stream attributes.** Outputs that serve a stream publish it as runtime
attributes in `outputs` (the attribute map from 0.21):

```text
outputs
outputid: 0
outputname: HTTP
plugin: httpd
outputenabled: 1
attribute: stream_mime=audio/mpeg
attribute: stream_uri=http://:8000/
OK
```

- `stream_uri`: the URI a client plays. If it has no host (`http://:8000/`), the
  client resolves it against the host it used to connect to MPD (`localhost` over a
  local socket). With `bind_to_address`, the host is that address. An output on a
  local socket publishes nothing.
- `stream_mime`: the stream's MIME type (for httpd, the encoder's).
- Names beginning with `stream_` are reserved for this, and read-only: `outputset`
  refuses them (`ACK [2@0] {outputset} Read-only attribute`).
- The values come from the configuration, so they don't change while MPD runs; a
  client plays the stream only while `outputenabled` is 1. Enabling or disabling
  already emits `idle output`.

Implemented for httpd (`http://…`) and snapcast (`snapcast-tcp://HOST:PORT/`,
`audio/x-snapcast-tcp`).

**2. A `streams` command.** `outputs` hides the attributes of outputs in other
partitions. A client that follows another partition would have to switch to it first.
`streams` lists the streams of all partitions (read permission):

```text
streams
outputid: 3
outputname: Snapcast
partition: kitchen
outputenabled: 1
stream_mime: audio/x-snapcast-tcp
stream_uri: snapcast-tcp://:1704/
OK
```

### Why this shape

- **Attributes instead of a new response format:** they exist, libmpdclient parses
  them (`mpd_output_get_attribute`), and clients that don't know these names ignore
  them.
- **No host by default:** MPD often binds to all addresses and can't know which one a
  client can reach (several interfaces, containers, NAT). The client knows the host it
  connected to. A configured `bind_to_address` gives a full URI.
- **Read-only:** the attributes describe the output; letting clients change them would
  let one client mislead the others.

### Questions

1. Is this something you'd accept, and is the shape right (attributes, reserved
   `stream_` prefix, `streams`)?
2. The relative URI (`http://:8000/`): acceptable, or do you prefer an explicit
   setting (say `stream_host`) and no URI without it?
3. For the snapcast output, `snapcast-tcp://` and `audio/x-snapcast-tcp` aren't
   registered anywhere; they are what a GStreamer Snapcast source uses for the same
   job. Fine, or should the snapcast output publish nothing until Snapcast itself
   defines a URI?
4. `streams` as its own command, or rather a flag/variant of `outputs` that includes
   other partitions' attributes?

I have the four commits ready (one change each, `NEWS` and `protocol.rst` included)
and will open a pull request if you agree with the shape.

---

## Notes for our discussion (not for upstream)

- **AI disclosure.** MPD has no rules on AI. The commits carry our `Co-Authored-By`
  trailer; MPD's history has none. Decide before the PR: keep the trailer, or remove
  it and say it in the PR text. Either way the PR text should say how the code was
  made, and you must be able to defend every line ("do not submit code you have not
  tested and/or do not understand").
- **Where to post:** the feature-request issue template has one heading ("Feature
  request"); Discussions is where MPD sends questions. For a design question to the
  maintainer, I'd use a feature-request issue.
- **What I left out on purpose:** `stream_id` and `stream_listeners` (Spec A's optional
  attributes). `stream_listeners` changes at runtime and would need a way for a
  plugin to emit `idle output`; that's a later, separate proposal. Without it, no
  new plugin API is needed at all.
- **Deviations from Spec A** (`docs/claude/mpd-design.md`), to carry back there:
  - attributes are published whether or not the output is enabled; clients check
    `outputenabled` (simpler, no thread-safety question in the plugins);
  - `streams` also prints `outputenabled`;
  - our Snapcast daemon output (phase 5) is not part of this; it stays in the fork.
- **Risk:** question 3. If the maintainer wants no `snapcast-tcp://` in MPD, commit
  f1cfe13a9 can be dropped without touching the others.
- **The framing** ("MPD stays the player; the client is one more listener") is on
  purpose: a proposal that reads like "play on the client" (Subsonic style) is the
  one most likely to be refused (round 3's verdict).
