# gst-snapcast-engine: the glue around snapcast-rs, without GStreamer

A library that owns everything with a lifecycle beyond a single GStreamer element: the
shared tokio runtime, the embedded Snapcast servers (one per port, shared by all
senders in a process), the clients, the control API, and the protocol between senders
and the shared server daemon. The GStreamer plugins only translate buffers, caps and
events into its calls.

**Who needs it:** contributors to this project, and anyone who wants the server or
client lifecycle in Rust without GStreamer. Not published on crates.io.

## Rules

- **No GStreamer, ever.** Reasons: the path upstream into snapcast-rs, one timing
  boundary, tests without GStreamer, and gstreamer-rs churn stays in the plugins.
  GStreamer code shared by both plugins goes into
  [`gst-snapcast-common`](../gst-snapcast-common/README.md).
- **One time base:** microseconds of `CLOCK_MONOTONIC` (`now_usec()`), the clock
  Snapcast uses for time sync. Callers translate to their own clock.
- **Logging with `tracing`**, no subscriber installed; work runs in spans with a
  `log_id` field.
- **Portable sender path** (`server`): Android is a near-term target, so no Linux-only
  APIs and no extra C libraries there.

Reasons and the rest: [docs/architecture.md](../../docs/architecture.md).

## Features

| Feature | What | snapcast-rs underneath |
|---|---|---|
| `server` | embedded servers shared per port (`server::acquire_stream`), mDNS (`mdns-sd`, pure Rust) | `snapcast-server` |
| `control` (implies `server`) | the JSON-RPC control API and Snapweb (`server::ControlOptions`) | `snapcast-control` (`http`, no `auth`) |
| `shared` (implies `server`, Unix) | the daemon's IPC protocol (`ipc`) | |
| `client` | embedded clients producing frames with a play-out time (`client::connect`) | `snapcast-client` (no default features) |

None is on by default; each crate enables what it needs. snapcast-rs's own features:
[snapcast-rs/README.md](../../snapcast-rs/README.md#build-features).

## API docs

`cargo doc -p gst-snapcast-engine --open`. Public items are documented.
