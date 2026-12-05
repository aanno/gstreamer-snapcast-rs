# Draft: issue to metaneutrons/snapcast-rs, "Design: add and remove embedder-fed streams while the server runs"

For the design discussion the maintainer asked for in #82. Our implementation:
aanno/snapcast-rs@1b5b3b5 (on `aanno/fixes`, based on 0.18.0; about 670 lines, 190
of them tests). No PR before the maintainer agrees on the shape. **Posted as issue #99
on 2026-12-05** (https://github.com/metaneutrons/snapcast-rs/issues/99); the text
below is the draft.

---

In #82 you suggested discussing runtime stream management separately (the player
queue from that list is #97). Here is what I need, what I built in my fork, and the
open questions. Before a PR, I'd like to know which shape you'd accept.

## The use case

An embedder that feeds the server itself (`add_stream` / `add_stream_with_config`,
no source readers) and whose streams come and go while the server runs:
- In my GStreamer sink, several pipelines in one process share one server port, each
  feeding one named stream. A pipeline can start after the server serves.
- A per-user daemon gives each media item that a DLNA media server offers its own
  stream, for as long as rooms play it.

Today the streams are fixed once `serve()` runs. `ServerCommand::AddStream` (URI
based) is rejected after `run()`, which is right, because the library owns no
readers. `RemoveStream` removes the stream from the state and clears it from groups.
But its encoder keeps running, the embedder's sender stays open, and the name
can't be used again.

## What I built (aanno/snapcast-rs@1b5b3b5)

- `ServerCommand::AddAudioStream { name, config: StreamConfig, response_tx }`, the
  runtime counterpart of `add_stream_with_config`. It:
  - creates the encoder;
  - lists the stream in the state;
  - registers its codec header with the sessions;
  - answers with the `mpsc::Sender<AudioFrame>`.

  Errors: an empty name, a running stream with that name, an invalid codec or
  sample format.
- `RemoveStream` also stops the stream's encoder (the embedder's sender then reports
  the channel as closed) and forgets its codec header, so the name can be added
  again. Encoders also stop when the server stops.
- A new client whose default stream (the first one) was removed starts on the first
  stream that can play, instead of on the removed one.
- Stream startup moved into a `StreamStarter`, shared by `serve()` and the command
  dispatcher, so both paths build a stream the same way.
- The URI-based `AddStream` stays rejected.
- Tests (`snapcast-tests/tests/runtime_streams.rs`, with real clients):
  - a stream added at runtime plays to a client moved onto it;
  - after the first stream is removed, new clients start on the next one;
  - a removed stream closes its sender, and its name is free again.

## Questions

1. **A command, or a method on a handle?** `SnapServer` moves into `serve()`, so I
   used a `ServerCommand` with a oneshot answer. Would you rather have a cloneable
   handle (e.g. `SnapServer::stream_handle()`) with `async fn add_stream(…)` and
   `remove_stream(…)`?
2. **Naming:** a new `AddAudioStream`, or `AddStream` with a source enum (`Uri(…)` /
   `Embedder(StreamConfig)`)? The second one breaks matching on `AddStream`.
3. **Removing a stream that groups play:** I keep your behaviour (the group's
   stream id is cleared, its clients get no audio) and only stop the encoder. Should
   the server move such groups to another stream instead, and if so, to which?
4. **Closing the sender as the "removed" signal:** is that enough for embedders, or
   should there be a `ServerEvent::StreamRemoved`?
5. **Split:** I can send this as two PRs: the `StreamStarter` refactor first (no
   behaviour change), then the command and the `RemoveStream` changes.

I'd rebase on the current `main` and follow the new contribution licence. Parts of
the implementation and of this text were written with AI assistance (Claude); I
reviewed and tested them.
