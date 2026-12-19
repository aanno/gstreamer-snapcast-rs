# Draft: PR to anacrolix/dms, "Add representations: other forms of an item, chosen by content negotiation"

The first PR to dms, from the branch `aanno/representation` (one commit, `e13cc83`, on
upstream's master at v1.9.1, `9472fa7`). **Posted as PR #205 on 2026-12-05**
(https://github.com/anacrolix/dms/pull/205): the description is the commit message,
and the text below is the first comment. State and outcome:
`docs/upstream-prs.md`. Follows issue #199, where the maintainer was open to a direct
integration and liked a pluggable backend.

What the text has to make clear (the user, 2026-12-05):
- the PoC works, and dms needs no GStreamer dependency for it;
- dms's changes stay lean: Snapcast and the session management live in
  gstreamer-snapcast-rs;
- there are no distribution packages yet, but a developer builds and installs the
  whole system easily;
- and per user, without root.

To post: push the branch (`git push origin aanno/representation` in `dlna/dms`), then
open the PR from `aanno:aanno/representation` into `anacrolix:master`. dms has no PR
template and no CLA; upstream's own commits carry AI session trailers, so the AI note
below is enough.

---

## Summary

Follow-up to #199. This adds a general hook, with no Snapcast code in it: a
`Representation` offers an item in another form than its media file, chosen by
content negotiation on the item's ordinary `/res` URL. Snapcast sessions would be the
first implementation, in a later PR if you want it; a stream URL from an external
tool, or a live transcode, could use the same hook.

Control points (BubbleUPnP and others) only pass on resources whose MIME types they
know, so a representation can't be an extra `<res>` in the listing. Instead, a
renderer that knows a representation names its type in the `Accept` header of its
request for the item:

```
GET /res?path=album/01.flac
Accept: audio/x-snapcast-tcp, audio/flac;q=0.5

200 OK
Content-Type: audio/x-snapcast-tcp
Vary: Accept

snapcast-tcp://192.168.1.10:1704/dms-3f2a9c01b7e4?control=1705
```

Every other request gets the media, as before.

### What this PR does

- `Server.Representations []Representation` (empty by default, so nothing changes
  unless an application or a later flag sets it).
- `Representation` has two methods:
  - `MimeTypes()`;
  - `Offer(r, item, mimeType) (body, ok, err)`.

  The item carries its path in `Server.FS`, its real path (`realFilePath`, for
  external tools) and its media type.
- dms does the negotiation once for all representations:
  - only types named explicitly count (`*/*` still gets the media);
  - the highest q wins, then the order of the list;
  - one that doesn't apply or fails hands on to the next, and finally to the media;
  - `HEAD` asks without starting work;
  - `Vary: Accept`, and `Cache-Control: no-store` on a representation.
- Only regular files under the media root qualify, as for transcodes since v1.9.0.
- Seven tests with a fake representation (`representation_test.go`), and a CHANGELOG
  entry.

### Where this is going: Snapcast sessions, without GStreamer in dms

There is a working proof of concept: two rooms play in sync, controlled from
BubbleUPnP, with dms offering each audio item as a Snapcast session. It is tested on
a real host with two renderers.

**Which branch holds what**, in my fork `aanno/dms`:
- **`aanno/representation`, this PR:** your master at v1.9.1 plus one commit, the
  general hook only. No Snapcast code, no docs of the PoC.
- **`aanno/fixes`, the proof of concept:** an older master plus the Snapcast parts
  (the negotiation written for Snapcast only, the daemon client, the flags) and their
  documentation, `README-snapcast.md`. That's where to look to see it work. It isn't
  meant for merging as it is: a later PR would rebuild the Snapcast part on top of
  this hook.

**dms needs no GStreamer for it, and no cgo.** It stays pure Go. The heavy lifting
is in a separate project, [gstreamer-snapcast-rs](https://github.com/aanno/gstreamer-snapcast-rs)
(Rust, GPL-3.0):
- the Snapcast server, in a per-user daemon;
- one session per item, which the daemon starts and supervises (a session outlives
  dms);
- the decoding.

dms only talks to that daemon over a Unix socket:
- two requests (`Hello`, `OpenSession`);
- the protocol is documented and declared stable for media servers
  ([docs/shared-server.md, "Stability"](https://github.com/aanno/gstreamer-snapcast-rs/blob/main/docs/shared-server.md)).

The protocol between renderer and media server is public too, under CC BY 4.0
([docs/dlna/dlna-snapcast-protocol.md](https://github.com/aanno/gstreamer-snapcast-rs/blob/main/docs/dlna/dlna-snapcast-protocol.md)),
so anyone can implement either side.

So dms's part stays small. On `aanno/fixes`, the Snapcast part is about 400
lines plus tests:
- the session URI templates;
- the socket client;
- a flag `-snapcastStream`.

`aanno/fixes` also has an optional feeder that runs a helper per item itself. I would
leave it out, so there is one way to do it. Without the daemon installed, dms simply
serves the media.

### Trying it

There are no distribution packages yet. A developer builds and installs the whole
system in a few commands, **per user, without root**:

```sh
# needs Rust (rustup) and the GStreamer 1.22+ development packages
git clone --recurse-submodules https://github.com/aanno/gstreamer-snapcast-rs
cd gstreamer-snapcast-rs
make install    # ~/.local/bin and ~/.local/share/gstreamer-1.0/plugins
```

- **No build tools on the machine:** `make dist` makes a tarball with an `install.sh`
  (also per user; `--system` for a system install).
- **Starting the daemon:** dms starts it on the first request; it is found on `PATH`,
  or through `GST_SNAPCAST_DAEMON`.
- **The renderer:** a renderer that asks for sessions is my gmrender-resurrect fork,
  a submodule of gstreamer-snapcast-rs (`dlna/gmrender-resurrect`).
- **dms:** the PoC branch `aanno/fixes` (this PR's branch alone has no Snapcast
  part yet).

How to set it up, dms's flags included:
[README-snapcast.md on `aanno/fixes`](https://github.com/aanno/dms/blob/aanno/fixes/README-snapcast.md).
The design is in
[docs/dlna.md](https://github.com/aanno/gstreamer-snapcast-rs/blob/main/docs/dlna.md).

### Verification

```
go vet ./...
go test -race ./...
```

All pass. `gofmt` reports `dlna/dms/dms.go`, but the same lines are reported on
master too, so I left the file's formatting alone.

### Questions

1. Is the shape of `Representation` right for you, or would you rather have a plain
   `func` hook?
2. Should the Snapcast representation then go into a package of its own (e.g.
   `dlna/dms/snapcast`), registered from `main.go` when `-snapcastStream` is given?

Parts of this change and of this text were written with AI assistance (Claude); I
reviewed and tested them.
