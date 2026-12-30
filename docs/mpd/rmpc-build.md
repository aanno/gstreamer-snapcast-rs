# Building our rmpc fork

How to build the terminal MPD client [rmpc](https://rmpc.mierak.dev) from the
submodule `mpd/rmpc` (branch `aanno/local-playback`) with **local playback**: rmpc
plays the current partition's stream on the machine it runs on, in sync with the
other rooms for a Snapcast stream. The overview: [README-mpd.md](../../README-mpd.md);
MPD: [mpd-build.md](mpd-build.md).

Everything else about rmpc (keys, themes, album art and the tools it uses for that):
its own documentation, <https://rmpc.mierak.dev>.

## What it needs

- **Rust:** a current stable toolchain (rmpc's `rust-version` is 1.97.1, newer than
  this project's MSRV). `rustup update stable` is enough.
- **GStreamer** development files, for the `local_playback` feature (through our crate
  `mpd-stream-player`):
  - Fedora: `sudo dnf install gstreamer1-devel gstreamer1-plugins-base-devel`
  - Debian: `sudo apt install libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev`
- **At runtime:** GStreamer's base and good plugins (`playbin`, `audioconvert`,
  `autoaudiosink`, `souphttpsrc` for an httpd stream; Fedora
  `gstreamer1-plugins-base gstreamer1-plugins-good`), and **`snapsrc`** for Snapcast
  streams: `make install` in this repository. rmpc doesn't link it; GStreamer finds it
  as an installed plugin (licences: `docs/claude/mpd-design.md`, decision 13).
- **This checkout:** the fork depends on `mpd-stream-player` by a path into this
  repository (`../../crates/mpd-stream-player`), so it builds only inside
  `gstreamer-snapcast-rs`, not as a lone clone of the fork.

## Build and install

```sh
cd mpd/rmpc
git checkout aanno/local-playback
cargo install --locked --path rmpc --features local_playback
```

That puts `rmpc` into `~/.cargo/bin`. For a build without installing:
`cargo build --release --features local_playback` (binary in `target/release/rmpc`).
Without `--features local_playback` you get plain rmpc, without GStreamer.

After updating the branch, run the `cargo install` line again.

Tried: `cargo build` and `cargo build --release` in `mpd/rmpc` (the user,
2026-12-19). `cargo install` and the rest: host test 32 G (`docs/testing-host.md`).

Nightly rustfmt (in the devcontainer's Dockerfile) is only for working on rmpc's code
(its `rustfmt.toml` uses nightly options), not for building it.

## Configure

In `~/.config/rmpc/config.ron` (rmpc writes a default one with
`rmpc config > ~/.config/rmpc/config.ron`):

```ron
    address: "musicbox:6600",     // your MPD; or the MPD_HOST variable
    local_playback: (
        enabled: true,            // on when rmpc starts; the key H switches it
        sink: "autoaudiosink",    // e.g. "pulsesink"
        // Only for stock MPD, which publishes no stream (README-mpd.md, "Stock MPD"):
        // fallback_url: Some("snapcast-tcp://<MPD>:1704/"),
    ),
```

All fields and the header display: `mpd/rmpc/README.md`, "Local playback". Changes to
`local_playback` take effect when rmpc starts again.

**Check:** start rmpc, press play. The header's `[zxcvH]` box shows `H` highlighted, and
the room appears in Snapweb as `<hostname> (rmpc)` (id `<hostname>-rmpc`; an
mpd-follower on the same machine is `<hostname> (follower)`). With our MPD fork the stream is found
by itself; nothing plays with stock MPD unless `fallback_url` is set.
