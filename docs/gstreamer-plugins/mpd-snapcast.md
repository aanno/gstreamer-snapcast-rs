Your direction is sound. Separating **discovery** (where the stream is) from **consumption** (who is listening) is the right split. Two corrections, though.

1. The key-value system mostly exists already. In MPD 0.21 Max Kellermann added an "attributes" map to outputs: these attributes are printed in the "outputs" response, and the new command "outputset" allows setting new values. libmpdclient also has mpd_output_get_attribute / first_attribute / next_attribute and mpd_send_output_set. Build on that instead of adding something parallel.
2. `idle streamplay` doesn't fit how MPD's idle works. `idle` only returns `changed: <subsystem>` (a noun such as `output` or `player`), and the client then re-queries the state. So you would want a subsystem, not a wait on a specific event.

---

## Point 1: Consumption signal ("streamplay")

The open question is who the consumer actually is. With Snapcast it's usually a **snapclient, not an MPD client**. A command that an MPD client has to send would only show what clients *intend*, not who is really listening.

| | A. Explicit lease command | B. Output-observed consumers | C. Hybrid: claims + observations |
|---|---|---|---|
| Mechanism | `streamclaim OUTPUT [consumer_id]` / `streamrelease`. The claim is tied to the connection and released implicitly when the connection closes. | The output plugin knows its connected sinks (snapclients, HTTP listeners) and publishes them as attributes such as `stream.consumers=3`. | Clients send claims (intent, possibly for autostart); the output reports actual consumers. |
| Notify | new `idle stream` subsystem | the existing `idle output` | `idle stream` |
| Pro | Works for any client; allows demand-driven start ("start the pipeline on the first claim") | No new command; reflects real consumers; works for non-MPD consumers | Most accurate; supports lazy start *and* true presence |
| Con | Only intent, not truth; a client that dies but keeps its connection open leaves a stale claim | Reactive only, can't trigger a start; depends on the plugin | Two sources of truth; harder to get accepted upstream |

**Option D, with zero protocol change:** use MPD client-to-client channels (`subscribe`, `sendmessage`, `readmessages`, `idle message`). Followers subscribe to a channel such as `stream:cast-42`, and whoever starts consuming posts there. This is good enough for a prototype of "follow" and needs nothing upstream.

**My pick:** B for upstream (smallest, generic), D for "follow" coordination right away, and A only if you need demand-driven start. "Follow" is really room/group control, which you deliberately left out of scope earlier, so don't put it back into the core protocol.

## Point 2: Output-provided key-value pairs

| | A. Reuse output attributes | B. Typed endpoint descriptors | C. Output event/metadata bus |
|---|---|---|---|
| Shape | `attribute: stream.uri=…`, `stream.mime=…`, `stream.id=…`, `stream.state=…` | A structured `endpoint` block in `outputs` (several per output: uri, mime, id, state, expires) | Outputs emit events (state, consumers, metadata) that the server forwards, e.g. as channel messages |
| Upstream cost | Minimal: add a "changed" notification from the plugin, a namespace convention, and a read-only flag | Medium: new response grammar | High |
| Pro | Exists today; clients already parse it | Self-describing; handles several endpoints cleanly | Most expressive |
| Con | Untyped, a protocol by convention; one endpoint per output unless keys get indexed (`stream.0.uri`) | Less flexible | Hard to keep stable; overlaps with idle and channels |

Improvements you need whichever option you choose:
- **Plugin-initiated change notification.** Today attributes are effectively static or only changed by clients. A plugin needs a way to signal "attributes changed", which fires `idle output`.
- **Read-only attributes.** `outputset stream.uri …` must fail with an `ACK`.
- **Reserved `stream.*` namespace**, documented in `protocol.rst`. That is your actual spec.
- **Value sanitization.** Newlines in a value break the line protocol, and an endpoint that should stay internal can leak.
- **Direction of metadata.** Track/stream metadata naturally flows *from MPD to the output* (there is already a tag-forwarding path, used by httpd/shout). The output should publish *endpoint* facts, not mirror song metadata back to the server.

**My pick:** A with these improvements, plus indexed keys if you need several endpoints. You can move to B later if maintainers ask for typing.

## Overall model

```text
discovery     : outputs → attribute: stream.*        (A, existing)
presence      : attribute: stream.consumers          (output-observed)
notification  : idle output                          (existing subsystem)
coordination  : channels (subscribe/sendmessage)     (existing, for "follow")
optional      : streamclaim  (only if lazy start is required)
```

Under this model the upstream change shrinks to roughly "plugins can update attributes at runtime and signal it, plus a documented `stream.*` namespace". That is much easier to get accepted than new commands.

## Questions to settle

1. Who sends the consumption signal: MPD clients, snapclients (observed by the output), or both?
2. Is lazy start (pipeline starts on the first consumer) a requirement? That alone decides whether you need A.
3. Target: upstream MPD (C++ plugin API) or your Rust server speaking an MPD-compatible protocol? The second lets you prototype A or C freely and upstream only the attribute convention.
4. Is the URI stable for the lifetime of the output, or a capability URI that rotates? This is still open from last time.

Your model is coherent: **partition = stream**, the output publishes an opaque `stream.uri`, the player claims the stream, and rooms stay outside MPD. Below I refine it into the Pseudo Code / Architecture stage, with one issue that blocks the design as it stands.

## Blocking issue: a snapclient can't pick a stream

As far as I know, the Snapcast client protocol has no stream selector. A snapclient sends `Hello` (host, ID, instance, version…), and the server plays it whatever stream its **group** is assigned to, which is set via JSON-RPC `Group.SetStream`. So `snapcast://host:1704/stream/cast-42` is not something a stock snapclient can honor. The path would just be decoration.

| | 1. One server port per partition | 2. The claim triggers group assignment | 3. Extended client honours the URI path |
|---|---|---|---|
| URI | `snapcast://host:17xx` (the stream is implicit) | `snapcast://host:1704?stream=cast-42` | `snapcast://host:1704/stream/cast-42` |
| Mechanism | The embedded engine has one listener per stream | The claim carries the snapclient ID; the output calls `Group.SetStream` | A custom Hello field or a first message |
| Pro | Trivial, stable, stock snapclient works | One server, snapweb keeps working across streams | Clean semantics |
| Con | Snapweb sees N servers, so moving a room between streams via snapweb breaks; ports to manage | The output touches room/group state, which conflicts with "rooms outside MPD" | Forks the protocol; stock clients ignore it |

Given your embedded engine and "URI is an implementation detail", **option 1 fits best**. Option 2 is the only one that keeps snapweb fully working. This needs a decision before the spec.

## Lease (option A)

Wire format, scoped to the current partition because partition = stream:

```text
streamclaim [CONSUMER_ID]
  → stream_uri: <opaque>
    stream_state: ready|starting
    OK
  → ACK [50@0] {streamclaim} no stream output in partition
streamrelease
  → OK
```

Lease lifetime alternatives:

| | Connection-bound | TTL plus renewal | Connection-bound, optional TTL |
|---|---|---|---|
| Release | Socket close | Expiry | Either |
| Fits | Players that already hold an idle connection | Short-lived connections, NAT/mobile | Both |
| Risk | A player that is half-dead but still connected keeps a stale claim (needs TCP keepalive) | Heartbeat traffic, clock policy | More spec surface |

**Pick: connection-bound.** Every real player already keeps an `idle` connection open. mpc-style one-shot clients aren't players, so they never claim.

`CONSUMER_ID` is optional and opaque, but recommend the snapclient ID. That gives external room tools (snapweb, your bridge) a way to correlate an MPD consumer with a Snapcast client without MPD knowing about rooms.

## Notification

- **a. Reuse `idle output`.** The output publishes `stream.consumers=N` (and `stream.state`) as attributes. There is no new subsystem; followers re-query `outputs`.
- **b. New `idle stream` subsystem** plus `streamconsumers` for listing. More explicit, but a new subsystem and a new command.

**Pick a.** It rides on the attribute back channel you already accepted. The server, not the plugin, keeps the consumer count as an attribute, so a plugin can't misreport it.

## Lazy start semantics

Define it strictly so it doesn't interfere with player state:

```text
claim on partition P:
  if output(P).endpoint absent: output.prepare()   # allocate port / register stream
  player state unchanged                          # no implicit play
last release:
  start a grace timer, then output.teardown() if still unclaimed and not playing
```

"Prepare" means the endpoint exists. It does not mean the output is open and playing. In MPD terms that is a new output lifecycle state between disabled and open.

## Per-partition output instantiation

This is where the C++ and Rust targets diverge:

- **C++ MPD:** outputs are instantiated from config and only *moved* between partitions (`moveoutput`). You'd need an **output template** (e.g. `audio_output { type "snapcast" per_partition "yes" }`) that is instantiated on `newpartition`, with the stream name taken from the partition name. That is a core change and the hardest upstream sell.
- **Rust rmpd:** a partition factory creates the output directly, so no core change is needed.

That points to a sequence: prototype in Rust, then upstream to MPD only the protocol surface (the `stream.*` attribute namespace, `streamclaim`/`streamrelease`, runtime attribute updates). Per-partition templates would come as a separate PR.

## Pseudo code (server side)

```text
on newpartition(name):
    out = snapcast_template.instantiate(stream_id=name)
    partition(name).attach(out)

on streamclaim(conn, cid):
    out = conn.partition.stream_output() or ACK
    out.prepare_if_needed()
    leases.add(conn, out, cid)
    out.attrs["stream.consumers"] = leases.count(out)   # emits idle output
    reply stream_uri=out.attrs["stream.uri"], stream_state=out.state

on conn_close / streamrelease(conn):
    out = leases.remove(conn)
    out.attrs["stream.consumers"] = leases.count(out)
    if count==0: schedule_teardown(out, grace)
```

## Open points

1. Stream selection: option 1 (port per stream) or option 2 (the claim drives `Group.SetStream`)? This decides how far snapweb remains usable.
2. Should a follower claim too, or only observe? If followers also play, they claim; if they only display, they just watch `idle output`.
3. Should `streamclaim` also be allowed on an explicit partition (`streamclaim PARTITION …`), so a player doesn't have to switch its connection's partition? That matters for one connection following several streams.

Your existing stack already does most of what we designed. Three earlier assumptions need correcting:

- **Option 2 (joining a stream through `Group.SetStream`) is already built, on the player side.** `snapsrc` reads `snapcast-tcp://host:1704/<stream>?control=1705` and itself calls `Group.SetStream` after each (re)connect. So MPD never touches room state. The player does the join, and rooms stay outside MPD as you wanted.
- **Presence is already observed.** The daemon counts listeners (connected clients in a group playing the stream) and pushes them to the sender as `Listeners` frames.
- **The URI format and MIME type exist:** `snapcast-tcp://…` and `audio/x-snapcast-tcp`. Reuse them rather than the `snapcast://` I made up earlier.

## The resulting architecture

```text
MPD partition "kitchen"
  └─ snapcast output  ── daemon IPC (Acquire/Pcm/Properties/Command/Listeners) ──► gst-snapcast-daemon
        attributes:                                                                  │ TCP 1704 / JSON-RPC 1705
          stream.uri=snapcast-tcp://h:1704/mpd-kitchen?control=1705                  ▼
          stream.listeners=N   (from Listeners frames → idle output)        snapsrc players (join themselves)
```

The MPD output plays the same role as a `snapsink`, minus GStreamer. The daemon and engine need no GStreamer either, which matters for C++ MPD.

## 1. The consumption signal: is `streamclaim` still needed?

With `Listeners` available, the claim isn't needed for presence. What's left for it is lazy start and the "the stream exists before the URI is handed out" guarantee (the same rule dms follows).

| | a. No claim | b. Claim as intent | c. Claim drives Enable |
|---|---|---|---|
| Endpoint | Acquired on the output's `Enable()`, kept while the partition exists | The same as a | Acquired on the first claim, released after the last release plus a grace period |
| Presence | `stream.listeners` | `stream.listeners` plus `stream.claims` | `stream.listeners` |
| New commands | none | claim/release | claim/release |
| Pro | Zero protocol commands; the upstream change is attributes only | Distinguishes "about to play" from "playing" | True lazy allocation |
| Con | The stream exists even when unused | Two counts to explain | Lifecycle logic in the core |

MPD already separates `Enable()`/`Disable()` from `Open()`/`Close()` in output plugins. Mapping *acquire → Enable* and *PCM → Open* gives you the "exists before the URI" guarantee for free. Daemon streams are cheap, so lazy start gains little. **I'd revise the earlier choice to (a)**, unless you have a concrete resource reason for lazy start.

## 2. The new problem: control flowing back (`Command` frames)

Snapweb and `snapsrc` send `Stream.Control` (play, pause, seek), which reaches the output as `Command`. In C++ MPD, output plugins cannot drive the player.

| | a. Core hook | b. Ignore commands | c. Bridge client |
|---|---|---|---|
| How | The output gets a callback into the partition's PlayerControl | Advertise no `controls`; only MPD clients control playback | A separate process subscribes to JSON-RPC `Stream.Control` and issues MPD commands |
| Pro | Native; Snapweb fully works | Trivial | No core change |
| Con | Core change, a hard upstream sell | Snapweb and room remotes are read-only | One more process, plus mapping the stream to its partition |

**My pick:** (a) in rmpd, and (b) or (c) for C++ upstream.

The other direction is easy. MPD already forwards tags to outputs, and player state reaches the output, so it can send `Properties` (metadata, `playbackStatus`, `position`).

## 3. C++ MPD and the IPC contract

Your `docs/shared-server.md` declares only the **media-server part** stable (`Hello`, `OpenSession`). The **sender part** (`Acquire`, `Pcm`, `Properties`, `Command`, `Listeners`) "may change with the plugins". An MPD output would be an external sender.

| | a. Stabilize the sender part | b. A C ABI over the engine | c. rmpd only |
|---|---|---|---|
| How | Declare `Acquire`, `Pcm`, `Properties`, `Command`, `Listeners` a contract (same rules as v2); the C++ client is a few hundred lines | A Rust `staticlib` with a C API, linked into MPD | Link `gst-snapcast-engine` directly (`acquire_stream`, `StreamHandle`) |
| Pro | MPD stays free of Rust and GStreamer; the framing is trivial | No IPC; embedded mode also works | Zero contract work, full features |
| Con | Commits you to a contract | A Rust toolchain in MPD's build: unlikely upstream | No C++ upstream path |

**Suggestion:** do (c) first to prove the design, then (a) when you go upstream.

The timestamps are simpler in MPD than in `snapsink`, because there's no pipeline clock and the source is a decoder, not a sound card:

```text
on Open / after Cancel / after a seek:  anchor = now_usec() + buffer_ms; frames = 0
on Play(chunk):  ts = anchor + frames * 1e6 / rate; send Pcm(ts, chunk); frames += n
                 block while ts - now_usec() > MAX_AHEAD (200 ms)
on Pause:        send nothing (as snapsink does); re-anchor on resume
```

## 4. Smaller points

- **Stream naming.** If partition = stream name, MPD's `default` partition collides with `gst-snapcast-session`'s default stream `default`, and the daemon would answer `StreamTaken`. Use a template such as `mpd-{partition}`, or answer the collision with an explicit `ACK`.
- **Server-wide options** come from the first acquirer of a port. MPD should acquire with a minimal set, or it fights with dms or Snapweb settings. Log the effective options from `Acquired`.
- **Security:** 1705 and 1780 are open without authentication, so `stream.uri` exposes nothing new. Note this in the RFC.
- **Followers that only display** watch `idle output` and `stream.listeners` (with the explicit-partition variant agreed in point 3).

## Open points

1. Do you have a concrete need for lazy start, or is (a) "acquire on Enable" acceptable? That decides whether any new command remains.
2. Control flowing back in rmpd: should `Stream.Control` from Snapweb drive the MPD partition (a), or should MPD clients remain the only controllers?
3. Are you willing to declare the sender IPC part stable (option 3a), or is C++ MPD deferred until after rmpd?

Two findings change the plan: rmpd's partitions can't carry this yet, and MPD's attribute names don't allow dots.

## 1. rmpd's partitions are not independent players

rmpd's own source says so in `rmpd-core/src/partition.rs`:

> rmpd partitions are *output groups* … The queue, player and playback status are daemon-wide and shared by every partition.

`AppState` holds a single `queue`, `status` and `engine` for the whole daemon, and `enableoutput` passes all enabled outputs to that one engine. So "partition = stream" is not possible on rmpd as it stands.

| | a. Players per partition | b. One rmpd process per stream | c. Players per partition, built in steps |
|---|---|---|---|
| How | Move `queue`, `status` and `engine` into the partition; command handlers look up the connection's partition | Each process is one stream; its `default` partition is the stream | `default` keeps today's `AppState`; a map of player sets serves the other partitions, migrated command by command |
| Effort | High: about 180 call sites in `rmpd-protocol` (queue 69, status 83, engine 31) | Low: only the output plugin | Medium |
| Pro | Correct model; could go upstream to rmpd (it has partition conformance tests) | Tests the output, the IPC and the control path right away | A working system after each step |
| Con | Large refactor of someone else's code | Not the target model; one port per process | A transitional state that lasts a while |

**Suggestion:** start with (b) to prove the output, IPC and control path, then do (c). Before (c), ask rmpd's maintainer whether per-partition players are wanted upstream.

## 2. Acquire on Enable: the drawbacks

- **The stream always exists.** Snapweb lists one stream per partition, even when nothing plays. That's cosmetic.
- **A partition can play to nobody.** The queue keeps advancing while no room listens. Unheard detection covers this, see below.
- **The first acquirer sets the server-wide options.** If rmpd starts first, its options win over dms. Configure them identically, or start the daemon with its own options.
- **rmpd has no Enable hook.** Its `AudioOutput` trait only has `start`, `write`, `stop` and `pause`, and `start` means opening for playback. You need either a new `enable`/`disable` pair on the trait, or to acquire the stream when the output is created or moved into a partition.

**Unheard detection is good enough, so it's 1a.** The listener count comes from the engine (`StreamHandle::on_listeners`), so rmpd gets it directly without the session helper. The policy, as a config option on the output:

```text
unheard_pause = 5      # seconds with listeners == 0 while playing → pause the partition; 0 = off
on listener back      → stay paused (as the session helper does; no automatic resume)
```

Pausing the partition is an ordinary state change, so MPD clients see it through `idle player`.

With 1a there is **no claim command at all**. The upstream change becomes attributes plus one read-only command.

## 3. Attribute names

MPD's `IsValidAttributeName`, which rmpd copies, allows only alphanumeric characters and `_`. `stream.uri` is therefore invalid. Use `stream_uri` and so on.

## 4. A side benefit for the DLNA design

The stream is now the partition, not the item, so it persists across tracks. The "follow a room to the next track" problem (finding 8 in your DLNA design) doesn't arise for MPD users: all rooms stay on the stream and the queue advances. That's the "one stream per group" alternative you rejected for dms, and here it comes naturally.

---

## Spec A: protocol extension (for upstream)

**Goal:** clients can discover externally consumable stream endpoints that an output publishes, and get notified when they change. No new player semantics.

**A.1 Output attributes.** These are reserved names, set only by the output plugin. They appear in `outputs` as `attribute: <name>=<value>`.

| Name | Value | Required |
|---|---|---|
| `stream_uri` | An opaque URI the client plays, e.g. `snapcast-tcp://h:1704/mpd-kitchen?control=1705` | yes |
| `stream_mime` | The transport's MIME type, e.g. `audio/x-snapcast-tcp` or `audio/flac` | yes |
| `stream_id` | The name on the distribution side | no |
| `stream_listeners` | A non-negative integer, if the plugin can observe listeners | no |

- The values are opaque to clients except for the scheme and MIME, which a client uses to pick its player.
- If an output has no endpoint (it is disabled, or not acquired yet), it leaves out `stream_uri`.
- `outputset` on a reserved name returns `ACK [2@0] {outputset} read-only attribute`.

**A.2 Notification.** Any change to a reserved attribute, including one the plugin makes itself, emits `changed: output`. Plugins need an "attributes changed" path into the event loop.

**A.3 Cross-partition discovery.** Followers need to find streams without switching their connection's partition.

| | i. Attributes only | ii. New `streams` command | iii. `outputs [PARTITION]` |
|---|---|---|---|
| How | The client runs `partition X` and then `outputs` | A read-only listing across all partitions | An optional argument on an existing command |
| Con | Changes the connection's state | One new command | Changes the meaning of an existing command; collides with how outputs are numbered per partition |

I recommend **ii**:

```text
streams
partition: kitchen
outputid: 3
stream_uri: snapcast-tcp://h:1704/mpd-kitchen?control=1705
stream_mime: audio/x-snapcast-tcp
stream_listeners: 2
partition: bath
...
OK
```

It lists only outputs that have a `stream_uri`, and it requires `read` permission.

**A.4 Compatibility.** Everything is additive: existing clients ignore unknown attributes, and no existing command changes its meaning.

**A.5 Non-goals.** Rooms and groups, claiming, authentication, and how a stream gets created.

---

## Spec B: control flowing back (rmpd only)

**B.1 Direction in.** Commands arrive through `StreamHandle::on_command`, which runs on the engine runtime and must not block. Forward them over an mpsc channel to the partition's task, which calls the same internal API the protocol handlers use.

| `Stream.Control` | Partition action |
|---|---|
| `play` | `play` if stopped, else `pause 0` |
| `pause` | `pause 1` |
| `playPause` | `pause` (toggle) |
| `stop` | `stop` |
| `setPosition {position}` | `seekcur <position>` |
| `seek {offset}` | `seekcur ±<offset>` |
| `next` / `previous` | `next` / `previous` |
| anything else | ignore and log |

**B.2 Direction out.** Send `Properties` on partition events (`player`, `options`, `playlist`). Position goes out on a state change or a seek only, not periodically, because clients extrapolate it.

| Property | Source |
|---|---|
| `playbackStatus` | the partition's state (`playing`, `paused`, `stopped`) |
| `position` | `elapsed` |
| `loopStatus` | `repeat` / `single` (`none`, `playlist`, `track`) |
| `shuffle` | `random` |
| `metadata` | from `currentsong`: title, artist, album, duration, plus `url` = the song's URI |
| `canPlay`, `canPause`, `canSeek`, `canControl` | always true |
| `canGoNext`, `canGoPrevious` | from the queue position |

**B.3 Rules.**
- **No echo loop.** Commands change the player's state, and the properties only report that state, so nothing is ever re-sent as a command.
- **Latency.** Pause and seek take effect only after up to `buffer-ms`, as in your DLNA design. Document it; there is no fix.
- **Volume.** It is not mapped. Room volume stays per Snapcast client, managed outside MPD.
- **Unheard detection.** The policy from section 2 runs in the same partition task.

---

## Decisions needed

1. rmpd approach: (b) now and (c) later, or go straight to (a) or (c)?
2. Stream naming: `mpd-{partition}` (my suggestion, which avoids colliding with the session helper's `default`), or configurable?
3. `streams` (A.3 ii): is that acceptable as the one new command?

No to both. `streams` and the `stream_*` attributes replace `streamurl`, and nothing needs `streamclaim` any more.

**Why `streamurl` is gone:** the `stream_uri` attribute in `outputs` covers the current partition, and `streams` covers all partitions. A `streamurl` would only repeat a subset of `streams`.

**Why `streamclaim` is gone:** each thing it was meant to do now has another source:

| Original purpose of the claim | Now handled by |
|---|---|
| Know who is listening | `stream_listeners`, which the engine observes directly |
| Lazy start, and the stream existing before its URI is handed out | Acquiring the stream when the output is enabled: it exists whenever `stream_uri` is published |
| Stop playing to nobody | Unheard detection (pause the partition) |
| Let followers react | They watch `idle output` and re-query `streams` |

The claim would only come back in two cases:
- **Lazy allocation becomes a real resource problem**, for example on a small device with many partitions.
- **An upstream output can't observe its listeners.** `stream_listeners` is optional, so such an output simply omits it. That's acceptable, and still no reason for a claim.

So the whole upstream extension is the reserved `stream_*` attributes, plugin-triggered `changed: output`, and the read-only `streams` command.

Next SPARC step: shall I lay out the architecture for the (b) PoC, meaning the rmpd snapcast output (lifecycle, IPC through the engine's `StreamHandle`, the command channel and unheard detection)?

The PoC can be built almost entirely from extension points rmpd already has:

- **Audio** goes through rmpd's `AudioOutput` trait: a new output type registered in its output registry, like `httpd`.
- **Control** goes through rmpd's `Integration` trait. MPRIS already uses it: an integration gets a `PlayerHandle` that, in rmpd's own words, "routes into the same command handlers the MPD protocol uses". That is exactly the path for `Stream.Control` coming back.
- **Snapcast** comes from `gst-snapcast-engine` with the `shared` feature only, which needs no GStreamer: `acquire_stream`, `StreamHandle::{send_pcm, set_properties, on_command, on_listeners}`.

## Shape (variant b: one rmpd process per stream)

```text
rmpd "kitchen" (MPD :6600)          rmpd "bath" (MPD :6601)
 ├─ output "snapcast"  (audio)       └─ …
 ├─ integration "snapcast" (control)
 └─ registry: name → Arc<StreamHandle>
          │ engine, mode = shared (autospawns the daemon)
          ▼
 gst-snapcast-daemon :1704 / :1705 / :1780
   streams: mpd-kitchen, mpd-bath, dms-…    ← one server, so Snapweb sees everything
```

Shared mode makes variant (b) cheap: all rmpd processes share one Snapcast server and one port, and each process is simply one stream.

## New crate: `rmpd-snapcast`

| Part | Role |
|---|---|
| `registry` | A process-wide `name → Arc<StreamHandle>` map; the handle outlives individual output instances |
| `SnapcastOutput: AudioOutput` | Audio only: resample, convert, timestamp, `send_pcm` |
| `SnapcastIntegration: Integration` | Owns the acquisition; properties out, commands in, listeners, the unheard policy, attributes |

### Where the `StreamHandle` lives

This is the key decision, because rmpd builds output instances per playback, through `factory(AudioFormat, …)`.

| | a. The integration owns it (registry) | b. The output owns it | c. An Enable/Disable hook in rmpd's output trait |
|---|---|---|---|
| Acquire | At integration start, which plays the role of Enable for the PoC | In `start()` | In `enable()` |
| Pro | No core change; the stream exists before any play, which gives the 1a guarantee | Simplest | Correct model; also needed for variant (c) and for rmpd upstream |
| Con | Two config blocks that must be linked | The stream exists only while playing or lingering, which breaks 1a | A core change to rmpd |

**Pick (a) now and (c) together with the per-partition refactor.**

## Audio path (`SnapcastOutput`)

- The Snapcast stream format is **fixed at acquire time** (`StreamOptions.format`), but rmpd hands outputs each track's own format. So the output resamples to the configured format with rmpd's existing resampler, then converts f32 to S16LE.
- `write` already runs on a blocking thread, so the blocking `send_pcm` is fine there.

```text
const LEAD = buffer_lead (e.g. 50 ms), MAX_AHEAD = 200 ms
write(samples):
    pcm = to_s16(resample(samples))
    ts  = anchor + frames * 1e6 / rate
    if ts < now_usec() + LEAD:            # after a pause, a seek, an underrun or start: self-healing
        anchor = now_usec() + LEAD; frames = 0; ts = anchor
    while ts - now_usec() > MAX_AHEAD: sleep(min(ts - now - MAX_AHEAD, 20 ms))
    handle.send_pcm(pcm, ts); frames += n
```

- The re-anchor rule covers pause, resume and seek without hooks into rmpd's flush handling.
- Audio already sent still plays out within `buffer_ms`, a latency you've already documented.
- Use `mixer_type = none`: room volume belongs to the Snapcast clients.

## Control path (`SnapcastIntegration`)

```text
run(ctx):
    h = acquire_stream(ServerOptions{mode: Shared, port, control, buffer_ms},
                       StreamOptions{name: stream, codec, format})
    registry.insert(output_name, h)
    publish_attrs(stream_uri, stream_mime="audio/x-snapcast-tcp", stream_id, stream_listeners=0)

    h.on_command(|c| cmd_tx.send(c))         # engine runtime: never block
    h.on_listeners(|n| lst_tx.send(n))

    loop select:
      ctx.events  → props = snapshot(ctx.player); h.set_properties(props)
      cmd_rx      → map(c) → ctx.player.{play,pause,toggle,stop,seek,next,previous}
      lst_rx      → publish_attrs(stream_listeners=n); unheard.update(n, state)
      unheard.fire → if state == playing: ctx.player.pause()
      ctx.shutdown → registry.remove; drop(h)  # release; the daemon lingers 60 s
```

- **Properties** are filled from `PlayerSnapshot` and `options()`, mapped as in Spec B. The MPRIS integration already does that mapping (`map_status`, `loop_status`, `metadata_for`), so copy it.
- **Seek with an offset** becomes `player.seek(elapsed + offset)`.
- **Unheard policy:** a timer starts at `listeners == 0` while playing, and after `unheard_pause` seconds the integration pauses the partition. It never resumes automatically.

## Changes to rmpd itself (small, additive)

1. **Publishing attributes.** An integration's context only has an event *receiver* and no access to the outputs. Add an extension to `PlayerHandle`, `set_output_attributes(output_name, map)`. The default returns `Unavailable`, which matches rmpd's own pattern for additive extensions. The implementation writes `OutputInfo.attributes` and emits `OutputsChanged`, so clients see `changed: output`.
2. **`outputset` guard.** Reject names starting with `stream_` (read-only).
3. **The `streams` command.** List all outputs that have a `stream_uri`, across partitions, with their `partition` field. In variant (b) that is just this process's own output.
4. **Registry entries:** `snapcast` for the output and `snapcast` for the integration.

## Config

```toml
[[audio_output]]
type = "snapcast"
name = "snapcast"
stream = "mpd-kitchen"        # (c) later: template "mpd-{partition}"
format = "48000:16:2"
codec = "flac"
mixer_type = "none"

[[integration]]
type = "snapcast"
output = "snapcast"           # links to the output above
port = 1704
control_port = 1705
buffer_ms = 1000
advertise_host = "nas.local"  # host part of stream_uri; default: hostname
unheard_pause = 5
```

## PoC steps

1. Create the crate with the registry and the output; the integration only acquires. Check it with `snapsrc`, or with the C++ snapclient plus `Group.SetStream` by hand.
2. Properties out and commands in: Snapweb's play/pause/seek/next drives rmpd, and `mpc` shows it.
3. Attributes, `changed: output`, the `outputset` guard and `streams`.
4. Unheard policy.
5. Two instances, two rooms, rooms moved in Snapweb, plus your aloop timing suite with an rmpd sender.

## Risks

- **Engine API stability.** The engine is your crate, so pin a git revision.
- **The worker's flush handling** for non-self-managed backends drops stale chunks before `write`. Check that seeks don't produce a burst.
- **The first acquirer sets the server-wide options:** start the daemon with explicit options, or keep them identical across all senders.

## Open points

1. Handle ownership: (a) for the PoC, agreed?
2. Two linked config blocks, or one output block that spawns its companion integration automatically (less configuration, but rmpd app wiring that's specific to Snapcast)?
3. `advertise_host`: a configured name, or derived from mDNS (the engine already announces `_snapcast._tcp`)?

You don't need a configured host, but the URI should still name one. Two reasons:

- **Your own URI spec requires it.** `docs/dlna/dlna-snapcast-protocol.md` says answers from a media server always name the host. An empty host (`snapcast-tcp:///stream` plus mDNS) is accepted only by `snapsrc`, and is meant for manual use.
- **mDNS is ambiguous** as soon as more than one Snapcast server is on the network, for example a C++ snapserver next to your daemon. It also depends on every consumer implementing the lookup.

How to fill in the host, three options:

| | a. Local address of the MPD connection (dms's approach) | b. Empty host plus mDNS | c. Configured `advertise_host` |
|---|---|---|---|
| How | Store `stream_uri` with the host left out; when answering `outputs` or `streams`, insert the local address of the client's TCP connection (IPv4 if the client came over IPv6, as dms does) | Publish `snapcast-tcp:///mpd-kitchen?control=1705` | Fixed in the config |
| Pro | No config; always an address the client can actually reach; matches dms's behaviour | Trivial | Explicit; works behind NAT or a reverse proxy |
| Con | The value depends on the connection (attributes are rendered per client); Unix-socket clients have no address | Only works with `snapsrc`; ambiguous with several servers | Configuration that can go stale |

**My pick: (a), with (c) as an optional override.** For Unix-socket connections, use (c) if set, otherwise the hostname.

The daemon runs on the same machine as rmpd (the shared server is per user, on the local host), so the address a client used to reach rmpd also reaches the daemon.

This changes Spec A slightly: the value of `stream_uri` may differ per connection, so clients must not treat it as globally identical. Use `stream_id` for comparisons and identity.

With that, the architecture is settled. The next SPARC step is refinement. Do you want a concrete task breakdown for PoC step 1 (crate layout, engine git dependency, the registry, `SnapcastOutput`, and a test against `snapsrc`), or should I write up the full design as a doc for your repository first?

Yes, it's possible, but in **rmpcd**, not in the rmpc TUI. rmpc's repository has two programs:

- **rmpc**, the terminal UI. It's a pure MPD client with no audio dependencies, and it's often used over SSH, so it's the wrong place to play audio.
- **rmpcd**, its companion daemon (early stage). It has an idle event loop, MPRIS, Lua plugins with triggers (`on_idle`, `on_state_change`, `on_song_change`, `on_start`, `on_reconnect`, `on_shutdown`), and `process.spawn`. That's the natural home for a follower.

## What it has today and what's missing

| Need | rmpc / rmpcd today | Gap |
|---|---|---|
| Connect to a partition | `partition`, `newpartition` and `listpartitions` in `rmpc-mpd`; rmpcd sees `status.partition` | No partition switch in rmpcd's Lua API. Doesn't matter for PoC (b): the follower simply connects to the right rmpd instance (port) |
| Read `stream_*` attributes | The `outputs` parser ignores `attribute:` lines and logs "unknown key" for each one | Parse them into `Output.attributes`, as a small PR to `rmpc-mpd` |
| The `streams` command | Missing | A new command in `rmpc-mpd`, once rmpd has it |
| Notification | Idle events are passed to plugins (`Output` arrives as a generic `PluginsEvent::Idle`) | None |
| Expose this to Lua | The `mpd.*` Lua API has playback, queue, stickers and messages, but no outputs | Add `mpd.outputs()` returning the attributes, or `mpd.streams()` |
| Play `snapcast-tcp://` | Nothing in rmpc | An external player, see below |
| Process control | `process.spawn` returns the PID and waits; the child is killed when its handle drops | Only crude stopping (spawning `kill <pid>`), and no stdout/stderr or exit events |
| Signal consumption | Not needed | `stream_listeners` is observed by the server as soon as the player connects |

## Three ways to build the follower

| | A. rmpcd Lua plugin plus `snapsrc` | B. Native rmpcd module with the engine's client feature | C. A standalone follower binary |
|---|---|---|---|
| How | The plugin watches `on_idle`/`on_state_change`, reads `stream_uri`, and spawns `gst-launch-1.0 playbin uri=<stream_uri>`, which picks up `snapsrc` through its URI handler and does the join itself | `gst-snapcast-engine` with the `client` feature, plus a timed audio sink (e.g. cpal) | `rmpc-mpd` as a library, plus `gstreamer-rs` with `playbin` and `snapsrc` |
| Upstream changes to rmpc | Two or three small PRs (attribute parsing, `mpd.outputs()`, better process handling) | A large native module plus an audio stack in rmpcd: unlikely to be accepted | None |
| Pro | Fits rmpcd's plugin ecosystem; `snapsrc` already handles the join, reconnects, timing and the session properties | No GStreamer on the client | Independent of rmpc's roadmap; full control over the lifecycle |
| Con | Crude process management; GStreamer is needed on the room machine | The engine's client only yields frames with a play-out time. Scheduling the play-out, compensating sink latency and drift (which GStreamer's clock does for `snapsrc`) is serious work | A separate daemon next to rmpcd; rmpcd's features aren't reused |

**My pick: C for the PoC, A as the target.** C needs nothing from rmpc's maintainer and is a few hundred lines. Once rmpd's `stream_*` attributes and `streams` exist, offer the small `rmpc-mpd` PRs and port the logic to an rmpcd plugin. Avoid B unless GStreamer on the client machines is a hard no.

## Follower behaviour (same for A and C)

```text
on start / reconnect / changed: output:
    uri = streams()[partition].stream_uri         # or attributes from outputs
    if follow_enabled and uri and uri != running_uri: restart player(uri)
    if not uri: stop player
player = gst-launch-1.0 playbin uri=<uri>         # snapsrc: Group.SetStream, reconnects, properties
pause / stop of the partition: the player keeps running (silence); Snapcast handles it
leaving the room = stop the player; the listener count drops, and unheard detection may pause the partition
```

## Gaps on the user side

- **Volume.** rmpc's volume keys send `setvol`, which fails or does nothing with `mixer_type = none`. Room volume is per Snapcast client (`Client.SetVolume`; `snapsrc` has `set-server-volume`). For the PoC that's acceptable, with volume set in Snapweb. Later the follower could take room volume as its own setting.
- **Several connections in one room.** If several rmpc instances follow the same partition on one machine, each spawns a player. Allow one follower per room, enforced by a lock file; rmpcd already has `instance_lock`.
- **Display.** The TUI could show `stream_listeners` and the follow state, which needs the attribute parsing PR.

## Open points

1. Is GStreamer acceptable on the room machines? That decides between A/C and B.
2. Should following be **always on**, joining whenever a `stream_uri` exists, or **tied to the partition's state**, joining only while it's playing? Always on gives instant start and lets unheard detection work; state-driven saves the connection while idle.
3. Should I check `snapsrc`'s exact element and URI-handler usage (`playbin` versus an explicit `snapsrc uri=… ! autoaudiosink`) and its `client-id` for a stable room identity?

No existing Rust MPD client fits better than rmpcd. For the PoC (variant C), the best base is the **`mpd_client` library** plus `gstreamer-rs` with `snapsrc` running in-process, as a small daemon of its own. rmpcd stays the target for the Lua-plugin route later.

## Other Rust MPD clients

| Candidate | What it is | Fit for the PoC |
|---|---|---|
| **`mpd_client`** (elomatreb) | A library, asynchronous using tokio, supporting protocol version 0.23 and binary responses, with a typed command API that converts responses into Rust structs | **Best base.** It has `raw_command` (needed for `streams` and the `attribute:` lines, which its typed `outputs` doesn't parse), a `Partition` idle subsystem, and a stable 1.x API |
| **mpdris2-rs** | A lightweight MPD-to-D-Bus bridge that exposes MPD player and playlist information on the MPRIS2 interface | The closest *structure* (headless daemon, idle loop, reconnect), so a good template to read. But it's MPRIS-specific and GPLv3, so a poor base to build on |
| **`mpd`** (rust-mpd) | A pure Rust version of libmpdclient; synchronous, older | Works, but would mean hand-written threads instead of async |
| **`rmpc-mpd`** | rmpc's internal client crate (version 0.0.1, in-workspace only) | Only as a git dependency, with an unstable API |
| **rmpcd** | A plugin daemon (Lua) | The target for route A later; needs the small rmpc PRs listed in my previous answer |

## `snapsrc`, used explicitly

`snapsrc` has no `uri` property: the `snapcast-tcp://` URI is only used when `playbin` picks the element through its URI handler. For explicit use, the follower parses `stream_uri` itself and sets the properties:

```text
snapsrc host=<host> port=<port> control-port=<control> stream=<stream>
        host-id=<room-id> display-name=<room> client-name=mpd-follower
        latency-ms=<sink latency> apply-volume=true
  ! audioconvert ! audioresample ! autoaudiosink
```

- **`host-id`** gives the room a stable identity. Without it, the MAC address is used, so several followers on one host would collide. With it, the server keeps the room's name and volume across sessions, which is what the gmrender rooms do.
- **`display-name`** is the name Snapweb shows; it's set only if the server doesn't have one yet.
- **Sessions:** with `stream` set, `snapsrc` joins the stream itself (`Group.SetStream`), keeps a control connection, and posts `snapcast-session` messages (stream, url, playback-status, position, title…).
- **Volume:** `set-server-volume(percent, mute)` is the room volume hook. That closes the gap I mentioned, where rmpc's `setvol` does nothing with `mixer_type = none`.
- **Pauses:** while the session is paused, `snapsrc` outputs GAP-flagged silence and the pipeline keeps playing. So "always joined" needs no special pause handling.

**One subtle point.** `snapsrc`'s session follows "the stream a controller moved this client's group to", for example when someone moves the room in Snapweb. The follower must not fight that. Rule: restart the pipeline only when **`stream_uri` changes**, never because the session reports another stream. The `stream` field of `snapcast-session` tells the follower that it was moved, and it can log or display that.

## Follower PoC (in-process, ~300–500 lines)

```text
config: mpd_addr, room_id, room_name, sink, latency_ms

loop (reconnect with backoff):
    client = mpd_client::Client::connect(mpd_addr)
    reconcile()                                   # on start / reconnect
    for ev in client.state_changes():
        if ev == Output or ev == Partition: reconcile()

reconcile():
    s = parse(raw_command("streams"))             # fall back to the outputs attributes
    uri = s[my_partition].stream_uri
    if uri == running_uri: return
    stop(pipeline)
    if uri: pipeline = build_snapsrc(parse_snap_uri(uri), room_id, room_name); play
    running_uri = uri

bus: snapcast-session → log/display (stream, title, state); error → rebuild after a backoff
optional: a local control socket or CLI for volume → emit set-server-volume
lock file per room_id                             # one follower per room
```

## Recommendation

1. **The PoC follower** is a new small crate: `mpd_client` plus `gstreamer` with `snapsrc` linked statically (`plugin_register_static`, as `gst-snapcast-session` does). It can live in your gst-snapcast-rs workspace, next to the session helper.
2. **Later:** route A on rmpcd. Upstream to rmpc the attribute parsing, `mpd.outputs()`/`mpd.streams()`, and better process handling, then port the follower to a plugin. Alternatively, rmpcd spawns your follower binary, which avoids the crude process management.

Open point: should the follower live in the gst-snapcast-rs workspace (it shares `snapsrc` and the release process), or in a separate repository next to the rmpd fork?

Here is a decided plan. The key move: the player client and the follower use **the same rule** and **the same library**. The only difference is that the player client also has a UI that sends commands.

## 1. The play rule (player client and follower)

```text
desired = partition.state ∈ {play, pause}  ∧  an endpoint is available
endpoint, chosen in this order:
  1. a stream with stream_mime = audio/x-snapcast-tcp → Snapcast pipeline (synchronized)
  2. any other stream_uri (e.g. httpd, audio/mpeg|flac|ogg) → HTTP pipeline (not synchronized)
  3. a configured fallback_url (stock MPD with httpd)       → HTTP pipeline
  4. none → no local audio; the client works as before

state:  stop → pipeline torn down
        play → pipeline running
        pause → Snapcast: keep running (snapsrc fills GAP silence)
                HTTP: pause the pipeline, reconnect when playback resumes
endpoint change (stream_uri differs) → rebuild; a session moved by Snapweb is not a change
```

The UI is unchanged: the user presses **play** as always, the partition goes to `play`, and the local pipeline starts. A follower sees the same state change through `idle player` and starts too. That is "if it plays, the follower plays".

Fallback level 3 works with stock MPD and stock rmpd, unsynchronized. With our server, the same client automatically gets Snapcast.

## 2. Explicit pipelines (your code)

```text
Snapcast:
  snapsrc host=H port=P control-port=C stream=S host-id=<room> display-name=<room>
          client-name=<rmpc|mpd-follower> latency-ms=<cfg>
    ! audioconvert ! audioresample ! <sink: autoaudiosink | pulsesink | pipewiresink>

HTTP:
  souphttpsrc location=<uri> is-live=true ! decodebin ! audioconvert ! audioresample ! <sink>
```

- `snapsrc` is registered statically (`plugin_register_static`), so it needs no plugin path at runtime.
- Volume: Snapcast uses `set-server-volume`, which is where `setvol` maps when it can't control the server's mixer. HTTP uses the sink's volume.

## 3. Codebases to modify

| Codebase | Status | Changes |
|---|---|---|
| **rmpd** (fork of M0Rf30/rmpd) | the server | New crate `rmpd-snapcast` (Snapcast output plus companion integration). `rmpd-plugin`: `PlayerHandle::set_output_attributes`. `rmpd-protocol`: the `streams` command, the `outputset` guard for `stream_*`, rendering the URI host per connection. `rmpd-player`: the **httpd output also publishes `stream_uri` and `stream_mime`**. Output and integration registries |
| **gst-snapcast-rs** (yours) | shared player plus follower | New library crate `mpd-stream-player`: state plus endpoint in, pipeline managed, no MPD library dependency. New binary `mpd-follower`: `mpd_client` (async, `raw_command` for `streams`) plus `mpd-stream-player`, lock file per room |
| **rmpc** (fork of mierak/rmpc) | the player client | `rmpc-mpd`: parse `attribute:` into `Output.attributes`, add `streams`. `rmpc`: a `local_playback` module behind the cargo feature `local-playback` and a config switch, fed from the existing idle handling in `core/event_loop.rs` (`IdleEvent::Player`, plus `Output`); it uses `mpd-stream-player` |
| **MPD (C++)** | upstream, later | `doc/protocol.rst`; the `streams` command; reserved, read-only attributes; plugin-triggered `changed: output`; the httpd output publishing `stream_uri` and `stream_mime` |

The Snapcast output never goes upstream. It stays in rmpd-snapcast, or later becomes a C++ output speaking the now-stable sender IPC.

## 4. Path upstream

The vehicle is the **httpd output**: endpoint discovery has value for everyone, even without Snapcast.

1. **MPD:** a discussion issue with the RFC, linking the PoC.
2. **MPD:** a documentation PR (`protocol.rst`: reserved attributes plus `streams`).
3. **MPD:** an implementation PR: reserved attributes, change notification, `streams`, httpd publishing.
4. **rmpd:** the same protocol surface (`streams`, the guard, httpd attributes, the `PlayerHandle` extension). Per-partition players (variant c) come as a separate proposal.
5. **rmpc:** attribute parsing and `streams` in `rmpc-mpd` (small, uncontroversial), then `local-playback` as an optional feature. If that's rejected, it stays in the fork.
6. **rmpcd:** the follower as a plugin that spawns `mpd-follower`, optional.

The PoC's own order: rmpd (b) with Snapcast and httpd attributes → `mpd-stream-player` plus `mpd-follower` → the rmpc feature → the MPD RFC.

## 5. Upstream spec for `streams` (in the style of `protocol.rst`)

```rst
Stream endpoints
----------------

An output may publish an externally consumable stream endpoint through the
following reserved, read-only output attributes (see :ref:`outputs`):

``stream_uri``       URI a client can play. Opaque except for the scheme. The
                     host part may depend on the client connection (MPD uses
                     the local address of the connection); compare streams by
                     ``stream_id``, not by URI.
``stream_mime``      MIME type of the stream transport (e.g. ``audio/mpeg``,
                     ``audio/x-snapcast-tcp``).
``stream_id``        Optional. Stable identifier of the stream.
``stream_listeners`` Optional. Number of consumers, if the output observes them.

An output without an available endpoint omits ``stream_uri``. ``outputset``
on a reserved attribute fails with ``ACK_ERROR_ARG``. Any change of a reserved
attribute, including one initiated by the output plugin, emits the ``output``
idle event.

:command:`streams`
    Lists the stream endpoints of all outputs in all partitions. One entry per
    output with a ``stream_uri``, starting with ``outputid``::

      outputid: 3
      outputname: Snapcast
      partition: kitchen
      stream_uri: snapcast-tcp://192.168.1.2:1704/mpd-kitchen?control=1705
      stream_mime: audio/x-snapcast-tcp
      stream_id: mpd-kitchen
      stream_listeners: 2
      OK

    Requires ``read`` permission. Does not change the connection's partition.
```

## Decision needed

**What should the follower follow?** I'm proposing it follows **the partition's state**, so it plays whenever anyone plays, not only when our PoC client does. Following only our client would need a marker of who started playback, which MPD doesn't have, and that would bring back something like a claim. Is following the partition state what you mean?



---

# Review 2026-12-15: decisions, findings, plan

The condensed design is `docs/claude/mpd-design.md` (decisions 1–13 there). This section
records the second round of the discussion and the plan. Nothing is implemented yet.

## Decided in this round (the user)

1. **IPC fixes: yes.** `Command` gets `params` (a JSON value); `params_json` is
   deprecated (still sent, removed with the next version bump). `Properties` gets the
   new optional fields, including `album_artist` and `track_number` (filled by
   `snapsink` from GStreamer tags). The sender part is declared stable **only on its
   first outside use**.
2. **`snapsrc` gets a `uri` property**, and the properties it replaces (`host`, `port`,
   `stream`, `control-port`) are deprecated: they keep working, marked with GLib's
   `DEPRECATED` flag and in the README, and are removed later.
3. **DASH: a misfit for now**, kept as a later example for Spec A. dash-mpd-rs parses,
   generates and downloads DASH manifests; it has no packager and no server, and can't
   play live manifests. A DASH output would need a segmenter (GStreamer's `dashsink`)
   and an HTTP server; playback works with `dashdemux2`. Latency 2–6 s, no sync
   between rooms. Value as an example: `stream_mime: application/dash+xml` shows Spec A
   doesn't care about the transport. (Beware: in DASH, "MPD" is the manifest.)
4. **The follower uses `mpd_client`** (MIT OR Apache-2.0, tokio; reference checkout
   `mpd/mpd_client`), not the `mpd` crate (its `Output` has no attributes, and it has
   no raw commands and no `partition`). `mpd_client` has `raw_command`, so `partition`,
   `streams` and `outputs` with attributes work; subsystem changes come as connection
   events. To check: does its idle follow a `partition` switch on the same connection?

## Findings

**Classic MPD** (reference checkout `mpd/MPD/`, GPL-2.0-or-later):

- **Spec A is small there.** Every output plugin can already override
  `AudioOutput::GetAttributes()` and `SetAttribute()` (`src/output/Interface.hxx`; ALSA
  does it for `dop` and `allowed_formats`). httpd and snapcast would return
  `stream_uri`/`stream_mime`, and `SetAttribute` refuses `stream_*`. New: a way for a
  plugin to say "my attributes changed" (`idle output`), and the `streams` command.
- **MPD already has a `snapcast` output** (since 0.23, `src/output/plugins/snapcast/`,
  about 1100 lines): a minimal Snapcast server inside MPD, one per output and port,
  with the stream protocol only (WAV, `bufferMs` 1000 fixed, tags as `StreamTags`,
  Zeroconf). No JSON-RPC, so no Snapweb, no groups, no choice of stream, no control.
  Not what we want as our path (the user: "nothing near to what we want"), but it
  matters twice: it is a **second upstream vehicle for Spec A** besides httpd
  (`stream_uri: snapcast-tcp://<MPD>:1704/`, `stream_mime: audio/x-snapcast-tcp`, no stream
  name, no control), and the RFC's reviewers will know it, so the RFC must say what
  our daemon adds (one server for all sources, Snapweb and groups, control flowing
  back). To test: does `snapsrc` play from MPD's built-in server?
- **Real partitions** exist (each with its own queue, player and outputs), so
  "partition = stream" needs no refactor.
- MPD uses `nlohmann_json` already (the snapcast plugin), so an IPC sender in C++ has
  its JSON library.
- **Spec B is the hard part in MPD:** output plugins only see `AudioOutputClient`
  (`ChunksConsumed`, `ApplyEnabled`); they never control the player, by design. A
  `Command` from the daemon must reach the partition's `PlayerControl` and playlist.
  Options: (a) a new hook from the output to its partition (an upstream design
  question); (b) the output connects to its own MPD as a client (like `meta_mpd.py`);
  (c) the daemon runs a small bridge that turns `Command` frames into MPD commands.
  To discuss.
- Contribution rules (and any rules on AI) still to read before contributing.

**rmpd's real partitions (variant a), sized:**

- The state is built for it: `AppState` is a `Clone` of `Arc`s, each connection owns
  its clone and knows its partition. A per-partition bundle (queue, status, engine,
  `atomic_state`, `stream_title`, `playback_error_count`, `stop_on_error`) swapped
  into the connection's clone on `partition` leaves the command handlers (about 300
  uses of `state.queue`/`status`/`engine`) untouched.
- `PlaybackEngine::set_outputs` exists, and outputs carry their partition: one engine
  per partition; `moveoutput` updates two engines.
- The work: about 12 files. The event bus gets a partition tag (the engine emits 40
  events; the library's scanner and watcher stay global; `idle` filters player,
  playlist, options and mixer events by partition); `QueuePlaybackManager` per
  partition; `PlayerStatus.updating_db` (21 uses) moves to a global place;
  `newpartition`/`delpartition` create and stop a bundle; the state file, MPRIS and
  history stay on `default`. Existing tests to keep green and extend:
  `rmpd-protocol/tests/partition_commands.rs`, `conformance/partition_conformance.rs`.
- Estimate: a medium PR, roughly 600–1200 changed lines with tests. Upstream: the gap
  is documented in rmpd's own code; ask the maintainer first.

**"Play on the server" (MPD) versus "play on the client" (Subsonic).** I found no
proposal to MPD for client playback that was rejected, and no discovery of the httpd
stream in MPD's tracker. What exists are workarounds around a configured URL: myMPD's
local playback (the browser plays the httpd stream; its maintainer points to a
satellite setup or the snapcast output), O!MPD and MMC4W adding httpd playback,
mpd-remote-streamer ("you must know the IP address"). My reading of the difference:
MPD (2003) began as a headless jukebox on the box with the speakers; the daemon *is*
the player and clients are remote controls, like a hi-fi and its remote. Subsonic
(2005, a Java web app) began as "my collection from anywhere"; the server is a
library and the browser or phone is the player; its jukebox mode is the afterthought,
just as httpd is MPD's. **For the RFC:** we don't change MPD's model. The queue and
the state stay on the server; the client becomes *one more speaker of the server*
(a Snapcast room, or an httpd listener). Framed that way it isn't "Subsonic inside
MPD", which is the proposal most likely to be refused. What's missing, and what the
workarounds show, is only discovery.

## Plan (for discussion; nothing starts before we agree)

**Phase 1, this repository (independent of the MPD question):**

1. IPC: `Command.params` (and `params_json` deprecated), the new `Properties` fields
   through the engine into the stream's Snapcast properties, `snapsink` filling
   `album_artist`/`track_number` from tags, the outside sender's rules and the daemon
   start rule in `docs/shared-server.md`. Tests: round trips, old frames without the
   new fields, a daemon test with `params`. Version stays 2.
2. `snapsrc`: the `uri` property; `host`, `port`, `stream`, `control-port` deprecated
   (flag, README); our scripts, tests and docs moved to `uri` (about 12 places).
3. `make check`, then one commit each.

**Phase 2, decide the server** (discussion): classic MPD, rmpd with real partitions,
or both (MPD for Spec A upstream, rmpd for the Snapcast output). My lean: MPD for
Spec A and httpd, since that is the upstream target anyway; the Snapcast sender
waits for the Spec B decision.

**Phase 3, Spec A in MPD** (fork): `GetAttributes` for httpd and snapcast, the
read-only guard, the attribute-changed notification, `streams`, `protocol.rst`. This
is the RFC's proof, usable with stock clients.

**Phase 4, the client side:** `mpd-stream-player` (MIT OR Apache-2.0, gstreamer-rs
only) and the follower on `mpd_client`; tested against phase 3 (httpd and MPD's
built-in snapcast output) before any sender of ours exists.

**Phase 5, our Snapcast sender:** in MPD (C++, an IPC sender; Spec B per the chosen
option) or in rmpd (Rust, variant a or b). The IPC's sender part is declared stable
here, on its first outside use.

**Phase 6:** rmpc's local playback; the MPD RFC (discussion issue); later examples
(DASH/HLS).

## Questions for the next round

1. Server: MPD, rmpd, or both?
2. Spec B in MPD: hook (a), self-client (b) or daemon bridge (c)?
3. rmpd's partitions: do we contribute them even if MPD becomes the server?
4. Phase 1 can start now, independent of 1–3. Go?

---

# Round 3, 2026-12-15: the server, Spec B, a verdict

## Decided (the user)

1. **Classic MPD for now.** The findings on rmpd stay recorded above ("rmpd's real
   partitions (variant a), sized") for later.
2. **rmpd only partitions first:** if we touch rmpd at all (unclear), we first build
   real partitions, offer them upstream, and build our parts on top of them.
3. **Spec B in MPD: a client of its own MPD** (option b), the cleanest of the three.
   Spec B is needed with classic MPD too.
4. Update these notes before phase 1.

## Spec B: where the MPD client lives

A correction first: the precedent is not in MPD. It is Snapcast's control script
`meta_mpd.py` (`reference/snapcast/server/etc/plug-ins/`): the C++ snapserver starts
it beside a stream, and it is an MPD client. It turns `Stream.Control` and
`Stream.SetProperty` (`volume` included) into MPD commands, and MPD's `idle` into the
stream's properties. MPD itself contains no such client (its `python/` directory holds
build scripts).

So option b is proven; the open choice is **who** is the client:

| | b1. The C++ output plugin connects to its own MPD | b2. Our daemon is the client (meta_mpd.py's place) |
|---|---|---|
| How | The plugin opens a client connection to MPD's own socket, sends `partition <p>`, and turns the daemon's `Command` frames into commands; it reads `idle` for the properties | The output's `Acquire` names MPD's address and partition; the daemon runs an MPD client (Rust, `mpd_client`) for that stream: `Stream.Control`/`SetProperty` → MPD commands, `idle` → properties |
| C++ in MPD | Output plus a protocol client, threads, reconnects | **Only audio and attributes**: no `Command`, no `Properties` frames |
| Code shared | None with the follower | The MPD side of the follower (`mpd_client`, state reading) |
| Precedent | None in MPD; unusual for an output to talk to its own server | Exactly `meta_mpd.py`'s architecture, inside our daemon instead of a script |
| Costs | Knows MPD's socket and password from its config | A new optional `Acquire` field (`mpd: {address, partition, password}`), compatible; the daemon gets an MPD client |
| Upstream | The Snapcast sender stays in the fork either way | Same; but less C++ to keep alive in a fork |

**My recommendation: b2.** It is your choice (the client of its own MPD), placed where
Snapcast itself puts it. The fork's C++ shrinks to a plain IPC audio sender, and the
MPD knowledge lives in Rust, shared with the follower. The IPC's sender part then
needs no `Command`/`Properties` from outside senders at first, which makes its
first outside use (and the stability declaration) smaller.

## Verdict: does this make MPD more versatile, and Snapcast more popular with MPD users?

**Snapcast is already the multiroom answer for MPD.** Snapcast's own README calls
MPD "one of the most generic ways to use Snapcast" and documents the `fifo` setup
first; Volumio and RuneAudio are MPD-based. So the question is not "will MPD users
discover Snapcast", but "will it get easier and do more".

What the parts give, honestly:

1. **Spec A (discovery) in upstream MPD: the most valuable part, and cheap.** It
   turns today's workarounds (myMPD, O!MPD, MMC4W, mpd-remote-streamer: all on a
   configured URL) into one protocol feature any client can use, with httpd and with
   MPD's built-in snapcast output, without any software of ours. If it lands, MPD
   gets more versatile in a real, small way: every client can offer "listen here".
   Risk: acceptance upstream (a strict maintainer; framing matters, see the "play on
   the server" note above). Even if refused, it costs little.
2. **Clients as Snapcast rooms (`mpd-stream-player`, the follower, rmpc):** real value
   for the people who want it ("this laptop plays along, in sync"), but a niche, and
   it depends on client authors adopting it. The follower is the piece most likely to
   be used on its own: it needs no client change.
3. **Our Snapcast sender and daemon for MPD:** it replaces `fifo` plus
   `meta_mpd.py` plus a separate snapserver with one output line, per partition, and
   puts MPD next to DLNA and GStreamer sources in one Snapcast server with Snapweb.
   That is our project's story more than the MPD community's: it needs our daemon,
   which is new, Rust and unknown there, while the existing users run the C++
   snapserver and the setup they have works. Expect few switchers; it is a showcase.

**Verdict:** Yes for versatility, mostly through Spec A, which is small and upstream.
Snapcast's popularity among MPD users would grow only a little: it is already the
default, and what we remove is configuration pain, not a barrier. The biggest gain
is for this project: MPD becomes one more source of the shared server, and the
protocol work gives us credibility upstream. So: aim for Spec A upstream as the main
goal, treat the client side as the user-facing demo, and the sender as our
integration, without expecting the MPD community to adopt our daemon.

## Plan, revised

1. **Phase 1 (this repository, now):** the IPC changes (`params`, `params_json`
   deprecated, the new `Properties` fields, `snapsink` tags, the outside sender's
   rules) and `snapsrc`'s `uri` property with the old properties deprecated. If b2 is
   chosen, the `Acquire` field for MPD control is designed here but built in phase 5.
2. **Phase 2:** read MPD's contribution rules (AI included); a fork `aanno/MPD` (the
   checkout is `mpd/MPD/`).
3. **Phase 3:** Spec A in MPD: `GetAttributes` for httpd and snapcast, the read-only
   guard, the attribute-changed notification, `streams`, `protocol.rst`.
4. **Phase 4:** `mpd-stream-player` and the follower (`mpd_client`), tested against
   phase 3 with httpd and MPD's built-in snapcast output (does `snapsrc` play from
   it?).
5. **Phase 5:** our Snapcast output in MPD (an IPC audio sender) and Spec B (b2: the
   daemon as MPD client, sharing the follower's MPD code). The IPC's sender part is
   declared stable here.
6. **Phase 6:** rmpc's local playback; the RFC to MPD; DASH/HLS as later examples;
   rmpd's partitions if we touch rmpd.

## Questions for the next round

1. Spec B: b1 or b2?
2. Phase 1: go?

---

# Phase 2, 2026-12-15: MPD's contribution rules, the fork

**The fork:** `mpd/MPD`, remotes `origin` = `aanno/MPD` (the fork, the user's),
`upstream` = `MusicPlayerDaemon/MPD`; branch `master`. Note: `.gitmodules` still names
the upstream URL for `mpd/MPD`, while the other forks name the fork's (rmpc, rmpd).

**MPD's rules** (`doc/developer.rst`, "Submitting Patches" and "Code Style"; no
`CONTRIBUTING` file, no PR template; the issue templates are bug report and feature
request, and questions go to GitHub Discussions):

- Pull requests on GitHub. **The change is documented in the commit message, not the
  PR description:** the problem, the cause, and how the patch fixes it.
- Every user- or developer-visible change gets a line in `NEWS`.
- One change per commit; no refactoring or style fixes mixed into a fix. Several
  commits per PR are fine (they cherry-pick). Amend instead of "fixup" commits;
  rebased, never merged; every commit in a series compiles.
- Address all review comments before asking for another review. "Do not submit code
  you have not tested and/or do not understand."
- Branches: `master` for features (the next major release, 0.26), `v0.25.x` for bug
  fixes only. Spec A is a feature: against `master`.
- Code: tabs (width 8); C++23, compiling with GCC 12 and clang 14; exception-safe;
  CamelCase for classes and functions, lower_case for variables; documented APIs; no
  `<filesystem>`, `<iostream>`, `<regex>`; errors as exceptions (`std::runtime_error`),
  `noexcept` where nothing throws, `assert()` for bugs. Build with `--werror` and as
  many plugins as possible.
- Commit subjects: `component/sub: what` (e.g. `decoder/gme: implement
  memory_decode()`), a body explaining why. No trailers in the history
  (`Signed-off-by`, `Co-Authored-By`: none in the last 200 commits).
- **AI:** no rules in the repository, and none found published (searched
  2026-12-15). So: disclose honestly in the PR (the user writes PR texts), keep
  every commit tested and understood (their own rule above).
- Licence: GPL-2.0-or-later (`COPYING`, `LICENSES/`); new files carry
  `SPDX-License-Identifier: GPL-2.0-or-later` and `Copyright The Music Player Daemon
  Project`.

**What this means for Spec A** (phase 3):

1. Before code goes upstream: a feature request or a Discussion with the RFC (the
   user writes it), so the maintainer can say no to the shape before we polish it.
2. The series, one change per commit, each with a `NEWS` line where visible:
   `output/Interface: let plugins report attribute changes` →
   `output/httpd: publish stream_uri and stream_mime` →
   `output/snapcast: publish stream_uri and stream_mime` →
   `command/output: refuse outputset on stream_* attributes` →
   `command: add "streams"` → `doc/protocol.rst` (or the doc in each commit).
3. In the fork: a branch `aanno/stream-attributes` on `master` for that series (the
   upstream candidate), and later a branch for our Snapcast daemon output on top of
   it (fork only).

**Building it here:** httpd and snapcast outputs are on by default and need no extra
library (the wave encoder is built in; `nlohmann_json` is optional, only for the
snapcast output's tags). Missing in the devcontainer: `meson` (≥ 1.2) and `ninja`;
`fmt` and `gtest` would come as Meson wraps (downloads) unless `libfmt-dev` and
`libgtest-dev` are installed. GCC 14 is there. Installing needs the user's OK.

---

# Phase 3, 2026-12-15: Spec A in MPD, built

Branch `aanno/stream-attributes` in `mpd/MPD` (fork `aanno/MPD`), on `master`
6c78945fb, not pushed. Four commits, each built with `--werror`, the test suite green
(28 tests, one new):

1. `output/httpd: publish the attributes "stream_uri" and "stream_mime"` (with the
   helper `src/output/StreamUri.cxx`, its test `test/output/TestStreamUri.cxx`, the
   convention in `protocol.rst`, "Stream attributes");
2. `output/snapcast: publish …` (`snapcast-tcp://HOST:PORT/`, `audio/x-snapcast-tcp`);
3. `command/output: refuse "outputset" on the reserved "stream_*" attributes`;
4. `command: add "streams"`.

Findings while building:

- **No new plugin API needed:** the URIs come from the configuration, and enabling or
  disabling an output already emits `idle output`. Attributes are published whether
  the output is enabled or not; clients check `outputenabled`. `stream_listeners`
  (dynamic) is left for later; it would need such an API.
- `outputs` hides the attributes of outputs in other partitions (`output/Print.cxx`),
  which is the reason for `streams`.
- Building: `meson setup output/dev --werror -Dauto_features=disabled -Dtest=true
  -Dwrap_mode=nodownload -Ddocumentation=disabled`, `ninja -C output/dev` (about 2
  minutes the first time), `meson test -C output/dev`. httpd and snapcast are built
  even with `auto_features=disabled`. Running it by hand: `output/dev/mpd --no-daemon
  <conf>` (0.26 has no daemon mode left).
- The manual: `sphinx-build -b html -d <out>/doctrees doc <out>/html` (or
  `-Ddocumentation=enabled`). `master` gives 10 warnings (duplicate "musicbrainz"
  targets, the theme option `github_url`, `--verbose`); the branch adds none.

The RFC draft: `docs/upstream/mpd-stream.md`. After the discussion with the user
(2026-12-15), the host of a `stream_uri` without `bind_to_address` is the placeholder
`<MPD>` (`http://<MPD>:8000/`) instead of empty; the four commits were rewritten
(fixups, the messages adjusted), each built again with `--werror`, tests green.

---

# Phase 4, 2026-12-15: the client side, built

Two new crates in this workspace, MIT OR Apache-2.0 (decision 13), with no GPL crate
of ours as a dependency:

- `crates/mpd-stream-player`: the play rule, the choice of stream, the `<MPD>`
  placeholder, a `playbin` per endpoint; tests against a small HTTP server streaming
  WAV like MPD's httpd output.
- `crates/mpd-follower`: `mpd_client` plus the library; one partition per process,
  waits for a partition that doesn't exist yet, reconnects, one follower per room
  (lock file).

Tried by hand against the fork's MPD (details in `crates/mpd-follower/README.md`):
httpd and MPD's built-in snapcast output both play the test tone correctly, pause,
partitions and reconnects behave as designed.

**Answer to the open question "does `snapsrc` play from MPD's built-in server?":**
yes, after a fix in snapcast-rs. MPD sends Server Settings as `{"bufferMs": 1000}`;
snapcast-rs required `latency`, `volume` and `muted` too, while the C++ client reads
them with defaults. The fork commit `fdfcab9` gives them the C++ defaults; it is a
small upstream PR candidate.

**Test tone without decoders:** MPD built with `-Dauto_features=disabled` has only the
DSD decoders (`dsf`, `dsdiff`). A DSF file with a sigma-delta-modulated sine plays,
and MPD converts it to PCM for the outputs. The generator was a 30-line Python script
(not kept in the repository).

---

# Phase 5, 2026-12-15: our Snapcast output in MPD and Spec B, built

- **MPD's output `snapcast_daemon`** (fork branch `aanno/snapcast-daemon`, one commit
  on top of `aanno/stream-attributes`): a C++ IPC audio sender of the daemon; it
  sends only audio and names its MPD in `Acquire.mpd`.
- **The daemon is the MPD client** of the output's partition (b2): the module `mpd` in
  `gst-snapcast-daemon`, on the new crate `mpd-partition` (MIT OR Apache-2.0, the MPD
  side moved out of `mpd-follower`, which now uses it too).
- **The IPC's sender part is stable** since 2026-12-15 (`docs/shared-server.md`).

Details, my choices (default stream name `mpd-<output>`, the stream appearing with the
first playback, unheard detection off by default) and what was tried:
`docs/claude/mpd-design.md`, "Spec B with classic MPD: built".

Building: nlohmann_json from the Debian package `nlohmann-json3-dev` (in the
Dockerfile since 2026-12-15; first it came through MPD's wrap, now removed),
configured with `-Dnlohmann_json=enabled -Dsnapcast_daemon=enabled`.

---

# Phase 6, 2026-12-15: rmpc's local playback, built

- **rmpc plays the partition's stream** (fork branch `aanno/local-playback`): its
  `rmpc-mpd` parses the output attributes, and the cargo feature `local_playback`
  plays the stream with `mpd-stream-player`, configured in rmpc's config.
- **Found on the way:** a client joining a paused partition resumed it (`snapsrc`'s
  "Play joins" through the daemon's bridge); `mpd-stream-player` turns `snapsrc`'s
  session control off.

Details, choices and what was tried: `docs/claude/mpd-design.md`, "rmpc's local
playback: built".
