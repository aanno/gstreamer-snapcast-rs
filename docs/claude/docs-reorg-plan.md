# Documentation reorganisation: the plan (2026-12-12)

Working file for the reorganisation agreed with the user on 2026-12-12. Delete it
when step 7 is done; the decisions go to `docs/claude/memory.md`.

## Decisions (the user, 2026-12-12)

- Sort the documentation by its readers. Every fact has **one home**; other documents
  link to it.
- Guides at the root as `README-*.md`, **short**: they are the place that points into
  `docs/` and the crate READMEs, not the place for details.
- MPD: one sentence, as an example of what could be added. Nothing more for now.
- No crate renames now; a "which crate do I need" table instead.
- Order of the steps: 1 this outline (review), 2 crate READMEs, 3 `README-gstreamer.md`,
  4 `README-dlna.md`, 5 `README-protocols.md`, 6 the new `README.md`, 7 links and
  renames. One commit per step, `make check` green.

## The layers

| Layer | Readers | Files |
|---|---|---|
| 1 Overview | everyone | `README.md` |
| 2 Guides | users, app developers | `README-gstreamer.md`, `README-dlna.md` |
| 3 Integration | system designers | `README-protocols.md` |
| 4 Reference | developers | `crates/*/README.md` |
| 5 Design, protocols | contributors | `docs/*.md` |
| 6 Development | contributors | `docs/development.md` (new), `docs/testing*.md`, `CLAUDE.md`, `docs/claude/` |

Length targets: `README.md` ~120 lines, each `README-*.md` ~150–200, a crate README
~40–150.

## 1. `README.md` (new, overview)

1. **What this is** (3–4 sentences): Snapcast multiroom audio, easy and without much
   configuration, from GStreamer apps and from DLNA/UPnP AV; built on snapcast-rs, no
   `snapserver`/`snapclient` needed. One sentence: other protocols can be added the
   same way, MPD for example.
2. **Pick your way in** (a table): reader / what you have → the guide.
   - I use GStreamer apps or write one → `README-gstreamer.md`
   - I use DLNA (media server, renderer, control point) → `README-dlna.md`
   - I want to bring Snapcast to another protocol or app → `README-protocols.md`
3. **Highlights** (bullets, one line each, a link each): one element for multiroom
   (`snapsink`, `snapsrc`); one shared server per user (the daemon, autospawned); rooms
   in sync to ~1 ms with ordinary DLNA control points (Snapcast sessions);
   **dlna-relay**: any DLNA renderer follows a master, no configuration; interop with
   the C++ Snapcast and Snapweb.
4. **What works today** (a table: area / state / where): sender, receiver, shared
   server, control (JSON-RPC, Snapweb), DLNA sessions (PoC), dlna-relay (tool),
   Android (not yet). Plus the main limitations in 3–4 bullets.
5. **Install** (short): `make install`, `make dist` tarball; details → `docs/install.md`.
6. **Which crate do I need** (a table): crate / what it is / who needs it / link to its
   README.
7. **Documentation map**: the layers above, one line per file group.
8. **License**.

Moves out of today's README: the status block (its details → `memory.md`, its summary
→ section 4), the element tables (→ crate READMEs), the repository layout (→
`docs/development.md`).

## 2. `README-gstreamer.md` (`git mv README.md`, then cut down)

Readers: users of GStreamer apps, and developers of apps with or without GStreamer
in them who want the elements.

1. **What you get**: `snapsink` (sender) and `snapsrc` (receiver), the diagram,
   "Why Snapcast as a GStreamer element?" (kept, short) and "when not to use it".
2. **Install and check**: `make install`, `gst-inspect-1.0 snapsink`; → `docs/install.md`.
3. **First steps** (today's "Trying the elements", "Sender and receivers on different
   machines"): three or four pipelines.
4. **In your own app**: `playbin` plays `snapcast-tcp://` URIs; `… ! snapsink` instead
   of a FIFO (the Mopidy example); messages the app may handle (`controls`,
   `snapcast-stream-listeners`, later the multiroom conventions); → `docs/pipelines.md`,
   `docs/snapsrc-session-control.md`.
5. **Recipes** (short, each a link): several rooms on one machine (PipeWire), desktop
   audio into Snapcast, `pulsesink` or `pipewiresink` → `docs/pipewire.md`.
6. **The shared server**: what `mode=auto` does, Snapweb on 1780; →
   `crates/gst-snapcast-daemon/README.md`, `docs/shared-server.md`.
7. **Reference**: properties, messages, features → the two plugin crate READMEs;
   debug categories → `docs/architecture.md` (Part 2).
8. **Troubleshooting** (today's "Debugging", short).

Moves out: element properties and build features (→ crate READMEs), devcontainer,
building, development, listening tests (→ `docs/development.md`, `docs/testing.md`),
paths (→ `docs/install.md`).

## 3. `README-dlna.md` (new)

Readers: DLNA users; developers of DLNA servers, renderers and control points.

1. **What you get**: rooms that play in sync with the control points you already have
   (BubbleUPnP, …), without changes to them. Two ways, which combine:
   - **Snapcast sessions**: a media server and renderers that speak them play one item
     in sync to the sample.
   - **dlna-relay**: any DLNA renderers follow one master renderer, no Snapcast needed,
     no configuration; with Snapcast sessions, the rooms are in sync and Pause/Seek
     stay with the session.
2. **What works with what** (the main table): role / app / works with us / upstream
   state / how to get it.
   - Media server: dms (our fork; upstream PR #205, issue #199); rygel (plain DLNA,
     not tried with sessions).
   - Renderer: gmrender-resurrect (our fork; upstream PR #303 draft, #302, issue #301);
     any renderer as master or follower of dlna-relay.
   - Control points: BubbleUPnP (best), yaacc, tutonaut (limits), UpPlay (doesn't
     work); → `docs/dlna-controllers.md`.
   - Relay: dlna-relay (ours, shipped).
   Honest note: today the forks are built from the submodules, no downloads.
3. **Quick start** (sessions): build and start dms, gmrender with
   `--representation …`, a control point; → `dlna/dms/README-snapcast.md`,
   `dlna/gmrender-resurrect/README-snapcast.md`.
4. **dlna-relay**: why it's great (3 bullets), three commands (`observe`, `run`,
   `--all`), the systemd unit; → `crates/dlna-relay/README.md`, `docs/dlna-relay.md`.
5. **For developers**: the protocol in one paragraph (content negotiation on the
   item's URL, `snapcast-tcp://` URI); → `docs/dlna-snapcast-protocol.md`,
   `README-protocols.md`.
6. **Further reading**: design (`docs/dlna-design.md`, renamed from `docs/dlna.md`),
   tests (`docs/dlna-tests.md`), other implementations (`docs/dlna-implementations.md`),
   upstream state (`docs/upstream-prs.md`).

## 4. `README-protocols.md` (new)

Readers: system designers and architects who want Snapcast in another protocol or
app.

1. **The idea**: the building blocks are reusable; DLNA is the first protocol built on
   them, MPD would be the next kind (one sentence).
2. **Five patterns** (a table: pattern / when / cost / details):
   1. In-process GStreamer: `snapsink`, `snapsrc` → `README-gstreamer.md`.
   2. The shared daemon and its socket: apps without GStreamer (dms is Go) →
      `docs/shared-server.md` (IPC, "Stability"), `dlna/dms/README-snapcast.md`.
   3. Sessions: a media item as a Snapcast stream, fed by `gst-snapcast-session` →
      `docs/session-sender.md`.
   4. Offering a session over HTTP content negotiation (representations) →
      `docs/dlna-snapcast-protocol.md`.
   5. GStreamer conventions for multiroom sources (shared controls, identity,
      redirect) → `docs/snapsrc-session-control.md`.
   And one without Snapcast: a control point that relays (dlna-relay) →
   `docs/dlna-relay.md`.
3. **Adding a protocol: a checklist**: which side (server, renderer, controller); which
   pattern; what the protocol must carry (the session URI, controls, identity);
   upstream path (an extension interface first, no Snapcast code in the first PR; the
   dms and gmrender experience).
4. **Rules that hold everywhere**: timing on the server's timeline, PCM/FLAC for
   interop, the engine without GStreamer; → `docs/architecture.md`.

## 5. Crate READMEs (new, `readme` set in each `Cargo.toml`)

Same skeleton for each: what it is (2–3 sentences), who needs it, how to use it
(properties, flags or API), details and links.

| Crate | Takes over from |
|---|---|
| `gst-plugin-snapsink` | README's element properties (snapsink rows), build features, messages |
| `gst-plugin-snapsrc` | README's element properties (snapsrc rows), URIs, messages |
| `gst-snapcast-daemon` | the command line, socket, Snapweb; links `docs/shared-server.md` |
| `gst-snapcast-session` | the command line; links `docs/session-sender.md` |
| `dlna-relay` | `docs/dlna-relay.md` part 1 (Usage); the doc keeps how it works and the comparison |
| `gst-snapcast-engine` | its features and the rule "no GStreamer"; links `docs/architecture.md` |
| `gst-snapcast-common` | a few lines (the log bridge) |

## 6. `docs/` changes

- New `docs/development.md`: devcontainer, building without it, repository layout,
  make targets, listening tests, debugging (all from today's README).
- New `docs/install.md`: `make install`, the tarball, paths, what goes where (from
  today's README "Install", "Paths").
- Rename `docs/dlna.md` → `docs/dlna-design.md` (it is the design, not a guide).
- `docs/dlna-relay.md`: usage moves to the crate README; it keeps parts 2 and 3.
- Everything else stays where it is.

## 7. Afterwards (step 7)

- Grep for links to moved sections and renamed files (docs, `CLAUDE.md`, the forks'
  `README-snapcast.md`, code comments, `docs/claude/memory.md`).
- `CLAUDE.md`: its long short version becomes a few lines plus pointers.
- Update the "status blocks" rule (memory): the status lives in `README.md` section 4.

## Progress

- Step 1 (outline): done, agreed.
- Step 2 (crate READMEs): done. Cargo picks up `README.md` in a crate root by itself, so
  no `readme` field. The root `README.md` still has the property tables until step 3;
  links to `README-gstreamer.md`, `README-dlna.md`, `README-protocols.md` point ahead
  (steps 3–5).
- Step 3: done. `README.md` → `README-gstreamer.md` (`git mv`, cut down); new
  `docs/install.md`, `docs/development.md`; the WirePlumber text → `docs/pipewire.md`
  section 4. Until step 6 there is no root `README.md`. The license section (with the
  CC BY 4.0 exception of `docs/dlna-snapcast-protocol.md`) must go into the new
  `README.md`.
- Step 4: done. `README-dlna.md`; `docs/dlna.md` → `docs/dlna-design.md` done here
  (not in step 7), with a stub at the old path for links from the forks and posted PR
  texts; frozen archives and `docs/upstream/dms-pr-representations.md` (the posted
  text) keep the old name.
- Step 6: done. The overview `README.md`, with the license.
- Step 5: done. `README-protocols.md`: six building blocks (the five patterns plus the
  relay), a diagram, a checklist, the rules.

## Answered (the user, 2026-12-12)

- `docs/development.md` and `docs/install.md` are new files.
- `README-dlna.md` links the forks' `README-snapcast.md`; they stay the home of the
  fork-specific details.
- The outline is agreed. This repo works on `main` from now on (fast-forwarded from
  `aanno/fixes`, which is deleted); the forks keep their `aanno/fixes`.
