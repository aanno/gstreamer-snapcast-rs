# Draft: PR to metaneutrons/snapcast-rs, "feat(client): let embedders turn off the player stream"

Branch `aanno/player-stream` in the snapcast-rs submodule (one commit on upstream
`main` at 0.18.2, `f5420d2`). Not pushed. Before opening the PR:

1. Review the commit, then sign it off yourself (the sign-off is your certification;
   the CLA check needs it):

   The branch is checked out in a worktree, so that the submodule itself stays on
   `aanno/fixes` (our build uses it). If the worktree is gone (it was in the
   scratchpad), `git worktree prune` and add a new one:

   ```sh
   cd snapcast-rs
   git worktree prune
   git worktree add /tmp/snr-pr aanno/player-stream
   cd /tmp/snr-pr
   git commit --amend -s --no-edit
   git push -u origin aanno/player-stream
   cd - && git worktree remove /tmp/snr-pr
   ```

2. Open the PR from `aanno:aanno/player-stream` into `metaneutrons:main`, with the
   text below (upstream's template: Summary, Verification, Contribution licence).
3. Post the declaration as a separate top-level comment, unedited:

   `I accept CONTRIBUTION-LICENSE v2 and license my contribution to this pull request under Apache-2.0.`

The commit has no `Co-Authored-By: Claude` trailer on purpose: upstream's CLA check
wants a `Signed-off-by` for every named co-author. It names the AI assistance in the
body instead, as upstream's PR #91 did.

---

## Summary

Follow-up to #82: the unbounded player queue for consumers that only read the audio
frames.

`SnapClient` queues every decoded chunk into `SnapClient::stream` for a pull-based
player, and also sends it as an `AudioFrame` on the audio channel. An embedder that
only consumes the `AudioFrame`s never drains the stream, so it grows without bound.
My case is a GStreamer source element that timestamps the frames and lets GStreamer
schedule playback.

This adds `SnapClient::set_player_stream(false)`, called before `run()`, which leaves
the stream unfilled. The default stays on, so snapclient-rs and existing embedders
behave as before.

Compatibility: `ClientConfig` is not touched, so existing struct literals (with or
without `..Default::default()`) keep compiling. The only signature change is in
the crate-private `Controller::new`, which now takes `Option<Arc<Mutex<Stream>>>`.

I first had this as a `ClientConfig::player_stream` field
(aanno/snapcast-rs@c141e5c); a setter on `SnapClient` keeps the config unchanged,
as you asked.

## Verification

```
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all
```

All pass. New tests:
- `controller::tests::player_stream_is_filled_when_given` and
  `without_player_stream_only_audio_frames_are_sent`: one PCM chunk through the
  controller, counting audio frames and queued chunks;
- `snapcast-tests/tests/audio.rs`,
  `audio_frames_without_player_stream_leave_the_stream_empty`: a client against a
  real server receives its audio frames while its stream stays empty.

Parts of this change were written with AI assistance (Claude); I reviewed and
tested it.

## Contribution licence

Declaration posted as a separate comment.
