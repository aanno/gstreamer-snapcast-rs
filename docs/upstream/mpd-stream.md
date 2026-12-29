# Draft: RFC to MusicPlayerDaemon/MPD, "Let outputs publish their stream, so clients can play it"

For discussion with the user first; the user writes and posts the final text (a
feature request issue or a GitHub Discussion, before any pull request). Design
background: `docs/claude/mpd-design.md` (Spec A), `docs/gstreamer-plugins/mpd-snapcast.md`
(rounds 2 and 3, phase 2). The implementation: branch `aanno/stream-attributes` in
the fork `aanno/MPD` (submodule `mpd/MPD`), four commits on `master` (`acbc58d6f`, rebased 2026-12-29; first on `6c78945fb`):

| Commit | Subject |
|---|---|
| 7cecaf9b0 | output/httpd: publish the attributes "stream_uri" and "stream_mime" |
| 3f1e63a2c | output/snapcast: publish the attributes "stream_uri" and "stream_mime" |
| 67b5c92d6 | command/output: refuse "outputset" on the reserved "stream_*" attributes |
| a66239b29 | command: add "streams" |

Built with `--werror`; the test suite passes (28 tests, one new: `TestOutput`, the
URI builder); tried by hand with two httpd outputs (TCP and a local socket), a
snapcast output and two partitions (before the placeholder `<MPD>`; after it, the
build of every commit, the tests and the manual again). The manual builds with Sphinx 8.1 with the same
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
URL and keeps it in its own configuration, where it goes stale when MPD's
configuration changes.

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
attribute: stream_uri=http://<MPD>:8000/
OK
```

- `stream_uri`: the URI a client plays. If its host is the placeholder `<MPD>`
  (`http://<MPD>:8000/`), the client replaces it with the host it used to connect
  to MPD (`localhost` over a local socket). With `bind_to_address`, the host is that
  address. An output on a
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
stream_uri: snapcast-tcp://<MPD>:1704/
OK
```

### Why this shape

- **Attributes instead of a new response format:** they exist, libmpdclient parses
  them (`mpd_output_get_attribute`), and clients that don't know these names ignore
  them.
- **A placeholder for the host:** MPD often binds to all addresses and can't know
  which one a client can reach (several interfaces, containers, NAT). The client
  knows the host it connected to. A configured `bind_to_address` gives a full URI.
  `<MPD>` is not a valid host on purpose: a client that doesn't replace it fails
  at once instead of connecting somewhere wrong, and a human reading `outputs` sees
  what is meant.
- **Read-only:** the attributes describe the output; letting clients change them would
  let one client mislead the others.

### Questions

1. Is this something you'd accept, and is the shape right (attributes, reserved
   `stream_` prefix, `streams`)?
2. The placeholder (`http://<MPD>:8000/`): acceptable, or do you prefer an explicit
   setting (say `stream_host`) and no URI without it?
3. For the snapcast output, `snapcast-tcp://` and `audio/x-snapcast-tcp` aren't
   registered anywhere; they are what a GStreamer Snapcast source uses for the same
   job. Fine, or should the snapcast output publish nothing until Snapcast itself
   defines a URI?
4. `streams` as its own command, or rather a flag/variant of `outputs` that includes
   other partitions' attributes?
5. Two more attributes I left out, to keep this small. Would you want them, now or
   later?
   - `stream_id`: a stable name for the stream, so clients compare streams by name
     rather than by URI (e.g. when two partitions feed the same Snapcast server).
   - `stream_listeners`: the number of clients listening. The httpd output has no
     access control; anyone who can reach the port can listen, and today nobody
     notices. A listener count makes that visible in every client. It changes at
     runtime, so the plugin would need a way to emit `idle output`; that's new
     plugin API, which is why it isn't in these commits.

I have the four commits ready (one change each, `NEWS` and `protocol.rst` included)
and will open a pull request if you agree with the shape.

---

## Notes for our discussion (not for upstream)

Decided with the user on 2026-12-15:

- **AI disclosure:** yes. The commits keep the `Co-Authored-By` trailer, and the PR
  text says how the code was made. You must be able to defend every line ("do not
  submit code you have not tested and/or do not understand").
- **Where to post:** a feature-request issue.
- **The placeholder `<MPD>`** replaces the empty host (`http://:8000/`): it reads
  better, it can't be mistaken for a working URI, and it doesn't clash with
  `snapsrc`'s `uri`, where an empty host means mDNS.
- **The problem section** has no links to other projects' issues: they were true but
  beside the point.
- **`stream_id` and `stream_listeners`** go in as question 5, not as code.
  `stream_listeners` is pitched as visibility (who can hear the stream), not as a
  security feature: it prevents nothing, and calling it security invites the answer
  "then use `bind_to_address` or a firewall".
- **Questions 3 and 4** stay: the snapcast output shows what the attributes are for,
  and a new command is easier to keep compatible than a changed `outputs`.
- **Deviations from Spec A** (`docs/claude/mpd-design.md`), to carry back there:
  - attributes are published whether or not the output is enabled; clients check
    `outputenabled` (simpler, no thread-safety question in the plugins);
  - `streams` also prints `outputenabled`;
  - our Snapcast daemon output (phase 5) is not part of this; it stays in the fork.
- **Risk:** question 3. If the maintainer wants no `snapcast-tcp://` in MPD, commit
  cf657ed12 can be dropped without touching the others. Ask directly in the issue.
- **The framing** ("MPD stays the player; the client is one more listener") is on
  purpose: a proposal that reads like "play on the client" (Subsonic style) is the
  one most likely to be refused (round 3's verdict).

## Still missing, after the planned steps (to decide later)

Listed on 2026-12-15, assuming the snapcast-rs fixes (stream status,
`Stream.SetProperty`), `setProperty` through to MPD and rmpc's local playback
(phase 6) are done. Nothing here is decided yet.

1. **The MPD sender's timing is not measured.** The `snapcast_daemon` output was only
   checked by ear; its offset and drift against the Snapcast timeline need an aloop
   run, as `snapsink` had (`make test-aloop`). The biggest gap for a sync product.
2. **A system MPD can't reach the per-user daemon.** The daemon lives in one user's
   `$XDG_RUNTIME_DIR`; MPD often runs as a system service under its own user. The
   output's `socket` setting is a workaround, not a design.
3. **The stream appears only with MPD's first playback** (MPD enables an output
   then), so Snapweb can't start MPD before that.
4. **No host test with real rooms** for MPD; everything ran in the devcontainer.
5. **MPD's software volume is unverified** with a non-DSD source (needs an MPD build
   with a PCM decoder). And **Snapweb can't set the stream's volume** (nor repeat or
   shuffle): it only knows room volumes, so these stay with MPD clients or other
   Snapcast controllers (`crates/gst-snapcast-daemon/README.md`, "Volume: two kinds,
   and Snapweb has only one"). A Snapweb change would be upstream work there.
6. **Smaller ones:** cover art (`artUrl`) isn't served; an MPD password, GCC 12 and
   clang 14 are untried; `mpd-follower` isn't in `make install` and has no user
   service.
7. **Not ours to do:** posting this RFC; offering the snapcast-rs commits upstream
   (the CLA); rmpd's real partitions, if we touch rmpd at all.
