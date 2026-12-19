# CLAUDE.md

Guidance for Claude Code (and other agents) working in this repository.

## What this is

Snapcast multiroom audio made easy, for GStreamer apps, DLNA/UPnP AV and (a proof of
concept) MPD, built in Rust on the embeddable engines of the
`snapcast-rs` submodule. Readers and their entry points: `README.md` (overview),
`README-gstreamer.md`, `README-dlna.md`, `README-mpd.md`, `README-protocols.md`. The crates:

- `snapsink` (`crates/gst-plugin-snapsink`, `GstBaseSink`): PCM in, embedded Snapcast **server** stream out.
- `snapsrc` (`crates/gst-plugin-snapsrc`, live `GstPushSrc`): embedded Snapcast **client** in, timestamped PCM out.
- `gst-snapcast-engine` (`crates/gst-snapcast-engine`): GStreamer-free glue (tokio runtime,
  servers shared per port, client lifecycle). Features `server` / `control` / `client` /
  `shared` (the daemon's IPC protocol).
- `gst-snapcast-common` (`crates/gst-snapcast-common`): GStreamer-side code shared by both
  plugins (so far the `tracing`/`log` → GStreamer debug log bridge).
- `gst-snapcast-daemon` (`crates/gst-snapcast-daemon`): the per-user shared
  server, a GStreamer-free binary around the engine (design: `docs/shared-server.md`).
- `gst-snapcast-session` (`crates/gst-snapcast-session`): a media file as a Snapcast
  session in that server, dms's session feeder (`docs/session-sender.md`).
- `dlna-relay` (`crates/dlna-relay`): the standalone DLNA relay, a UPnP control point
  without GStreamer and Snapcast, on the `rupnp/` submodule (fork, fixes go upstream like
  snapcast-rs's; `docs/dlna/dlna-relay.md`).
- `mpd-stream-player` (`crates/mpd-stream-player`, library) and `mpd-follower`
  (`crates/mpd-follower`, binary): playing the stream an MPD partition publishes;
  `mpd-partition` (`crates/mpd-partition`, library): the MPD connection shared by the
  follower and the daemon's MPD bridge.
  **MIT OR Apache-2.0, not GPL**: they must never depend on our GPL crates; `snapsrc` is
  loaded at runtime as an installed plugin (`docs/claude/mpd-design.md`, decisions 9, 13).

Architecture, dependency rules (with reasons), threads, logging and the interfaces
(environment variables, debug categories): `docs/architecture.md`. Keep it current.
The original design rationale is in `docs/gstreamer-plugins/dlna-rs-gstreamer-2.md`.
`-1.md` is broader DLNA/UPnP background; read it only when needed.

**Read `docs/claude/memory.md` first.** It holds the current state, the decisions in force,
the open limitations and the plan. Keep it up to date: update State and Plan when a step
is done, and record new decisions with a date. History, frozen, read only when needed:
`docs/claude/memory-old-2026-11-22.md` (the prototype P1–P4, fixed limitations, all
measurements), `docs/claude/memory-old-2026-12-04.md` (the daemon, the DLNA PoC,
PipeWire, the session helper, Snapweb for DLNA) and
`docs/claude/memory-old-relay-2026-12-12.md` (`dlna-relay`'s development: design
reasons, measurements, library search, steps 1–3, host test 30).

Short version (2026-12-15): the feasibility prototype ended with a go (2026-11-22,
`docs/evaluation.md`); `snapsink`, `snapsrc` and the shared server daemon work (C++
interop, ~1 ms timing, an hour of endurance, Snapweb). DLNA: a proof of concept with
Snapcast sessions in the dms and gmrender forks (`docs/dlna/dlna-design.md`), upstream PRs
open (`docs/upstream-prs.md`); `dlna-relay` is a shipped tool (the gmrender relay is
frozen on `aanno/relay`). B, the GStreamer multiroom conventions in `snapsrc`
(`docs/snapsrc-session-control.md`), is built (2026-12-13, with gmrender's side on the
fork branch `aanno/snapcast-on-representation`) and passed host test 31 with two rooms
(2026-12-13/14, runs 4 and 5; run 5 with dms's Snapcast representation). MPD: a proof
of concept, phases 1–6 built (2026-12-15, `docs/claude/mpd-design.md`): MPD publishes
its streams, the daemon is the MPD client of a `snapcast_daemon` output, and
`mpd-follower` and rmpc's local playback play the stream. The table "What works today" in
`README.md` is the public status; `docs/claude/memory.md` the detailed one.

## Documentation

Sorted by readers (2026-12-12): overview `README.md`; guides `README-*.md` (short, they
point into `docs/` and the crate READMEs); reference `crates/*/README.md` (properties,
flags, features); design and protocols in `docs/`; development in
`docs/development.md`, `docs/testing*.md`. **Every fact has one home**; other files
link to it. A new property or flag goes into its crate README; a state change into
`docs/claude/memory.md` and, if public, the status table in `README.md`. The DLNA
documents are in `docs/dlna/` (since 2026-12-19); `docs/dlna.md` and
`docs/dlna-snapcast-protocol.md` are only stubs for links in posted PR texts.

## Commands

```sh
make                               # lists the targets
make setup                         # once: git hooks here and in snapcast-rs
make check                         # fmt + clippy (-D warnings) + tests + rustdoc (-D warnings)
cargo test -p gst-plugin-snapsink  # single crate
make inspect                       # gst-inspect-1.0 the built plugins
make test-interop                  # #[ignore]d tests against the C++ snapclient/snapserver
make test-aloop                    # #[ignore]d timing tests on the snd-aloop card (offset, drift)
make test-aloop-shared             # the same, with the sender in the shared server daemon
make test-endurance                # F3: an hour on the snd-aloop card, CSV per minute
make test-mdns                     # #[ignore]d mDNS discovery tests (need multicast)
make doctor                        # what this machine has (tools, elements, sound devices)
make check-installed               # are the plugins GStreamer loads and the daemon up to date?
make install / make listen-all     # per-user install; listening tests (scripts/listen.sh)
make dist                          # release tarball with install.sh (target/dist/)
GST_PLUGIN_PATH=$PWD/target/debug GST_DEBUG=snapsink:6 gst-launch-1.0 audiotestsrc num-buffers=50 ! snapsink
```

Run `make check` before declaring work done.

## Architecture rules

- **`gst-snapcast-engine` must never depend on GStreamer.** Plugin crates only translate
  buffers/caps/events to engine calls. Reasons (2026-11-21; *not* Android, which has
  GStreamer): the path upstream into snapcast-rs, one timing boundary (the engine speaks
  only `CLOCK_MONOTONIC` µs), tests without GStreamer, and gstreamer-rs churn stays in the
  plugins. Shared code that needs GStreamer goes into `gst-snapcast-common`.
- **Only `gst-snapcast-engine` uses snapcast-rs** (2026-12-19). Other crates go
  through the engine's API; they may name snapcast-rs in comments and `tracing` targets.
- **Android is a near-term target for the sender** (`snapsink` and the engine's `server`
  feature). Keep that path portable: no Linux-only APIs and no extra system C libraries.
  The receiver (`snapsrc`, `client` feature) is desktop-only. Android already has a
  websocket-based Snapcast client app.
- **One shared embedded `SnapServer` per port**, owned by `gst-snapcast-engine`
  (`server::acquire_stream`). Each `snapsink` feeds one named stream (`stream` property).
  Do not create servers anywhere else.
- Async work runs on `gst_snapcast_engine::runtime()`. Never block a GStreamer streaming
  thread on async code without a bound or timeout, and never create ad-hoc runtimes.
- **Timing:** `snapsrc` must derive PTS from Snapcast server time, never from network
  arrival time. `snapsink` must map buffer PTS/running time onto the server timeline.
  Both must answer latency queries properly. This is the hard part of the project;
  document clock decisions in code comments.
- Interoperability with C++ Snapcast: use PCM or FLAC. `f32lz4` is snapcast-rs-only.

## snapcast-rs submodule

- `snapcast-rs/` is a git submodule (fork `aanno/snapcast-rs` of
  `metaneutrons/snapcast-rs`) with **its own Cargo workspace**, excluded from ours.
  Its crates are wired in via path deps in the root `Cargo.toml` `[workspace.dependencies]`.
  Add new uses there, not in individual crates.
- **snapcast-rs changes are meant to go upstream to `metaneutrons/snapcast-rs`.** Each one
  is a small, self-contained PR candidate with tests and docs. Follow its conventions (its
  own `make check`, conventional commits, its git hooks), and keep project-specific hacks
  out of it. Develop in the fork (submodule) and commit there separately. Afterwards,
  commit the updated submodule pointer in this repo as its own commit.
- Prefer working around a limitation in `gst-snapcast-engine` if that stays clean. Change
  snapcast-rs when the right fix belongs in the library (e.g. runtime `add_stream`/`remove_stream`).
- Keep the `version` of the path deps in sync with `snapcast-rs/Cargo.toml`.

## DLNA submodules (PoC, `docs/dlna/dlna-design.md`)

- `dlna/dms` (fork `aanno/dms` of `anacrolix/dms`, Go) and `dlna/gmrender-resurrect`
  (fork `aanno/gmrender-resurrect` of `hzeller/gmrender-resurrect`, C), both on branch
  `aanno/snapcast-on-representation` (on top of each one's `aanno/representation`,
  the upstream PR; since 2026-12-14; their `aanno/fixes` are frozen). Same workflow as `snapcast-rs`: develop and commit in the fork, then bump
  the pointer here as its own commit (`build(deps): bump dms (<what>)`).
- They are not part of `make check` and not of the Cargo workspace. Follow each
  project's own conventions; keep changes small and upstreamable where possible, and mark
  PoC-only hacks as such.

## MPD submodules (proof of concept, `docs/claude/mpd-design.md`)

- `mpd/MPD` (classic MPD, GPL-2.0-or-later; the server for now), `mpd/rmpd` (fork
  `aanno/rmpd` of M0Rf30/rmpd, MIT OR Apache-2.0), `mpd/rmpc` (fork `aanno/rmpc` of
  mierak/rmpc, BSD-3-Clause), `mpd/mpd_client` (reference for the follower). Our branches:
  MPD `aanno/stream-attributes` and `aanno/snapcast-daemon`, rmpc `aanno/local-playback`.
  The user commits these submodule pointers. The same workflow as the DLNA
  submodules; not part of `make check`.
- **MPD's rules** (`mpd/MPD/doc/developer.rst`): the change is explained in the commit
  message (problem, cause, fix), not the PR; a `NEWS` line for visible changes; one
  change per commit, every commit compiles; subjects `component/sub: what`; tabs,
  C++23 (GCC 12, clang 14). No rules on AI there; the user writes PR texts.
- **rmpc has rules for AI** (`mpd/rmpc/AGENTS.md`, `CONTRIBUTING.md`): `(AI-assisted)`
  in every commit message; never create issues or PRs.
- No linking of our GPL crates into them (decided 2026-12-15): rmpd talks to the daemon
  over its IPC, the clients load `snapsrc` as an installed GStreamer plugin. Our code in
  the forks is under the fork's licence.

## Reference submodules (read-only)

- `reference/snapcast` (C++ Snapcast, v0.35.0) and `reference/snapweb` (v0.9.3) are
  for reading only: the JSON-RPC API spec (`reference/snapcast/doc/json_rpc_api/`) and
  what Snapweb calls (`reference/snapweb/src/snapcontrol.ts`). Never build, link, copy
  code from, or commit into them.
- They are shallow and `update = none`, so `--recurse-submodules` skips them. Fetch them
  with `git submodule update --init --checkout reference/snapcast reference/snapweb`.
- Pin a new release by checking out its tag inside the submodule, then commit the pointer.

## Code conventions

- **Commit messages: Conventional Commits** (since 2026-11-22, enforced by
  `.githooks/commit-msg`; `make setup`), like snapcast-rs: `type(scope): description`.
  Scopes: `snapsink`, `snapsrc`, `engine`, `common`, `tests`, `scripts`, `docs`,
  `memory`; the submodule pointer is `build(deps): bump snapcast-rs (<what>)`. The
  pre-commit hook runs `cargo fmt --check`, pre-push runs `make check`.

- Edition 2024, MSRV 1.94.1 (dictated by snapcast-rs). Toolchain: `rust-toolchain.toml` (stable).
- gstreamer-rs 0.25. Follow the gst-plugins-rs layout: `src/<element>/mod.rs` holds the
  `glib::wrapper!` and `register()`, and `src/<element>/imp.rs` holds the subclass implementation.
  Use `LazyLock` statics for the debug category, properties, metadata and pad templates.
- Logging inside elements: `gst::{error,warning,info,debug,trace}!(CAT, imp = self, ...)`.
  In `gst-snapcast-engine`, use `tracing` (as snapcast-rs does); never install a subscriber
  there. The plugins bridge it into the GStreamer debug log (`gst_snapcast_common::log`,
  categories `snapcast-*`); engine work that belongs to an element runs in a span with a
  `log_id` field. Do not use `println!`.
- Errors posted to the bus: `gst::error_msg!` / `gst::element_imp_error!`. No `unwrap()`
  on runtime data paths. `unwrap()` on mutex locks and `expect("type checked upstream")`
  in property setters are fine.
- Properties that cannot change while running use `.mutable_ready()`.
- Lints are configured in the root `Cargo.toml` (`[workspace.lints]`). Every crate has
  `[lints] workspace = true`. Public items of `gst-snapcast-engine` need docs.
- License: GPL-3.0-only (matches snapcast-rs). `plugin_define!` uses `"GPL"`, because
  GStreamer only accepts fixed license names.

## Tests

All tests, their requirements, how to read the aloop results, and gotchas with solutions:
`docs/testing.md`, `docs/testing-host.md`, `docs/testing-devcontainer.md`. When you find a
new problem with the test setup and its fix, add it to the gotchas there.

- Integration tests live in `crates/<plugin>/tests/`. They call `gst::init()` once, then
  `<lib>::plugin_register_static()`, and then build pipelines with `gst::parse::launch`.
  Elements from gst-plugins-base/good (`audiotestsrc`, `audioconvert`, `fakesink`)
  are available in the devcontainer.
- Bound every pipeline wait with a timeout (`bus.timed_pop_filtered`).
- Network tests should bind ephemeral ports so they can run in parallel: `snapsink port=0`,
  then read `bound-port`.
- The C++ reference `snapserver`/`snapclient` (Debian 0.31; upstream is 0.34) are installed
  in the devcontainer for interop testing only. Never link against them. Tests that need
  them must be `#[ignore]`d or env-gated, so `make check` works without them.
  Name the binaries via `SNAPCLIENT`/`SNAPSERVER` (default: `PATH`), and add them to
  `make test-interop`.
- Tests that need sound devices use the `snd-aloop` card, are `#[ignore]`d, and run via
  `make test-aloop` (one at a time). Loopback subdevice 0 belongs to those tests; 2 is the
  devcontainer's ALSA `default`.
- Makefile targets and `scripts/` must also work on the user's Fedora host (outside the
  container, without `GST_PLUGIN_PATH`). Don't assume Debian paths; use
  `pkg-config --variable=pluginsdir gstreamer-1.0`.
- The tool shell does not get the devcontainer's `containerEnv`, so set `GST_PLUGIN_PATH`
  explicitly when running `gst-launch-1.0` by hand.

## Environment

- **Installing packages** (apt, pip, `cargo install`, …) is possible, but discuss it
  with the user first (2026-12-13). Packages that should stay belong in
  `.devcontainer/Dockerfile`; an `apt install` in the container is gone after a rebuild.
- Devcontainer: `.devcontainer/Dockerfile` (Debian trixie, GStreamer 1.26 dev packages,
  ALSA elements/tools, C++ snapserver/snapclient 0.31 as interop peers). Host: Fedora 45,
  rootless Podman with SELinux (`--userns=keep-id`, the container runs as `spc_t`), and
  `--device=/dev/snd` for the host's `snd-aloop` card.
  `GST_PLUGIN_PATH=${workspaceFolder}/target/debug` is set.
- The devcontainer has no audio server: `~/.asoundrc` (from `.devcontainer/asoundrc`) makes
  ALSA `default` a dmix on the loopback card. Don't use `pipewiresink` there (it deadlocks on stop
  with PipeWire 1.4.2). On the host it works, but `pulsesink` is the recommended sink (2026-11-29, `docs/pipewire.md` section 2). Claude Code's config is on a named volume (`CLAUDE_CONFIG_DIR=~/.claude`).
- VS Code tasks, CodeLLDB launch configs and rust-analyzer settings are in
  `gstreamer-snapcast-rs.code-workspace` (`.vscode/` is git-ignored).
- `Cargo.lock` is committed (the plugins are shipped artifacts).

## MCP: xerj (local code and doc search)

The `xerj` MCP server indexes this repo (`ax-docs`) and the `snapcast-rs` submodule
(`ax-snapcast-rs-docs`), with a link graph (brain `gstreamer-snapcast-rs`). Usage,
caveats and known problems: `docs/claude/mcp-xerj.md`.

- **Use it for:**
  - Finding a definition in `snapcast-rs` (`xerj_def`, or `xerj_search` with a plain-string query).
  - Questions phrased in prose about the docs or design (`xerj_semantic_search`, `field=body`).
  - Finding which code a doc section refers to (`xerj_brain_ego`).
- **Prefer Grep/Read for:** exact strings, files changed since the last index (the index is
  a host-side snapshot and does not update itself), and anything that must be complete.
- Always pass `_source` and `max_tokens`, or hits return whole files. Check line numbers
  before relying on them after recent edits.
- Never send xerj field reports or corpus feedback, and never use `rerank`, unless the
  user asks. Both send data off the machine.
- If xerj is down (`xerj_status`), fall back to Grep. Node, gateway and indexing run on the
  host: `scripts/xerj-host.sh up` (the user runs it; it refuses to run in the container).

## MCP: memory (persistent agent memory)

The `memory` MCP server (doobidoo mcp-memory-service, on the host) stores memories that
can be searched by meaning. The store is shared with other projects. Setup, tools and
caveats: `docs/claude/mcp-memory.md`.

- **Every memory you write must carry at least one of the tags `gstreamer` or `snapcast`.**
  Add more specific tags as needed. Filter searches by these tags.
- Use it for insights that should outlive a session but don't belong in a commit:
  debugging findings, environment gotchas, approaches that failed and why. Search it at
  the start of a task when past experience could help (e.g. timing, interop, Podman issues).
- `docs/claude/memory.md` stays the source of truth for state, decisions and plan. Don't
  duplicate it into the MCP store, and don't use the MCP store instead of updating it.
- No secrets: the server allows anonymous access. Mark throwaway entries `temporary`
  and delete them.
- If storage calls fail, run `memory_health` first, then see the setup notes in the doc.
