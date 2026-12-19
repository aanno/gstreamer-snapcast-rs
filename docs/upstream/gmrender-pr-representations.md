# Draft: PR to hzeller/gmrender-resurrect, "Ask media servers for other representations of an item (--representation)"

PR A of `docs/upstream/gmrender-representations-plan.md`, from the gmrender fork's
branch `aanno/representation` (one commit, `bb94882`, on upstream's `master` `8a99c64`).
**Not posted yet** (2026-12-12). The renderer's side of dms PR #205; follows issue
#301, with PR #302 (`PlayMedium`) open.

To post (the user): `git -C dlna/gmrender-resurrect push origin aanno/representation`,
then open the PR from `aanno:aanno/representation` into `hzeller:master`. The PR
description is the commit message (GitHub fills it in for a one-commit PR); the text
below is the first comment. Edit as you like.

---

## Summary

Follow-up to #301. This adds a general feature with no Snapcast code in it: a media
server may offer an item in another form than its media file, and gmediarender asks
for it by ordinary HTTP content negotiation on the item's `http://` URL. It is the
renderer's side of anacrolix/dms#205, which adds the server's side to dms.

```
GET /res?path=album/01.flac             (after a HEAD with the same header)
Accept: audio/x-snapcast-tcp

200 OK
Content-Type: audio/x-snapcast-tcp

snapcast-tcp://192.168.1.10:1704/dms-3f2a9c01b7e4?control=1705
```

gmediarender then plays that URI instead of the item; the controller keeps seeing the
item's URL. Every other answer plays the item as before.

### What this PR does

- `--representation <mime-type>` (repeatable, optionally `;q=`; no wildcards). Without
  it nothing changes: no request is sent.
- `src/representation.{c,h}`: `HEAD` with the `Accept` header; only if the answer is a
  `200` with a configured type, a `GET` for the URI (the first line of the body). 15 s
  timeouts: a server may need a moment to set up what it offers. A server that knows
  nothing of this answers the `HEAD` with the media's type, so it costs one small
  request per item.
- The URI is played only if the output can play its scheme: a new optional
  `can_play_uri` in `struct output_module`; the GStreamer output answers it with
  `gst_uri_protocol_is_supported()`.
- The next item is resolved when it is set (`SetNextAVTransportURI`), not in
  `about-to-finish`, so the gapless switch doesn't wait for the network.
- Docs: `INSTALL.md` and the manpage.
- Tests: `make check` runs `representation_test` (`test-helpers.h`) against a fake
  server on the loopback: offered, media answered, 404, a body that isn't a URI, a URI
  the output can't play, nothing configured, no server.

### Where this is going: Snapcast sessions

With dms offering each audio item as a Snapcast session, rooms play in sync. There is a
working proof of concept, tested on a real host with two renderers and BubbleUPnP. The
Snapcast source for GStreamer, `snapsrc`, and the per-user Snapcast server are in a
separate project, [gstreamer-snapcast-rs](https://github.com/aanno/gstreamer-snapcast-rs)
(Rust, GPL-3.0). The protocol between renderer and media server is public, under
CC BY 4.0
([docs/dlna/dlna-snapcast-protocol.md](https://github.com/aanno/gstreamer-snapcast-rs/blob/main/docs/dlna/dlna-snapcast-protocol.md)).

With this PR alone, a gmediarender with `snapsrc` installed already joins a session and
plays in sync. Pause, Seek and the position don't reach the session yet. In my fork
(`aanno/fixes`, the proof of concept, not meant for merging as it is) that is Snapcast
code inside gmediarender's GStreamer output. My plan is to move it into `snapsrc`
instead, behind standard GStreamer mechanisms (a state change or a seek event becomes
the session's command, position queries answered from the session, `request-state`
when another room pauses). gmediarender would then need only small general changes,
and no Snapcast code at all.

### Verification

- `make check` passes; built with `-Wall` without new warnings.
- By hand, against dms: with a server that offers a session, gmediarender plays the
  `snapcast-tcp://` URI; with a plain dms, it plays the item (one extra `HEAD`).

### Questions

1. **GLib 2.66** (2020) for `GUri`, and GIO for the HTTP requests: is that acceptable,
   or should it work with older GLib?
2. The requests run in the UPnP action thread, as `SetAVTransportURI` already does its
   work there, and block for up to the timeout. Fine, or would you prefer them
   asynchronous?
3. `make check` is new to the project. Keep the test, or leave it out?

Parts of this change and of this text were written with AI assistance (Claude); I
reviewed and tested them.
