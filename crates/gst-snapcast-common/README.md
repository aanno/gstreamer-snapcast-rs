# gst-snapcast-common: GStreamer code shared by the plugins

The GStreamer-side code that both `snapsink` and `snapsrc` need. So far: the bridge
from `tracing`/`log` (what [`gst-snapcast-engine`](../gst-snapcast-engine/README.md)
and snapcast-rs log with) into the GStreamer debug log, with categories `snapcast-*`.

```sh
GST_DEBUG=snapsink:6,snapcast-*:5 gst-launch-1.0 audiotestsrc num-buffers=50 ! snapsink
```

**Who needs it:** contributors. Unlike the engine, this crate may depend on GStreamer.
The categories and `GST_SNAPCAST_TRACING`: [docs/architecture.md](../../docs/architecture.md),
Part 2.
