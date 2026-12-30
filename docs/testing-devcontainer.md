# Testing in the devcontainer

The devcontainer has everything for building, `make check`, `make test-interop` and
`make test-aloop`. It has **no speakers and no audio server**: its only sound card is
the host's `snd-aloop` loopback card. Real listening tests belong on the host
([testing-host.md](testing-host.md)). Overview of all tests: [testing.md](testing.md).

## Host preparation: the loopback card

The container's sound card comes from the host's `snd-aloop` kernel module. Load it on the
host (Fedora 45 here) **before** the container starts, and make that permanent:

```sh
# on the host, once:
echo snd_aloop | sudo tee /etc/modules-load.d/snd_aloop.conf   # load it at every boot
sudo modprobe snd_aloop                                        # and now, without a reboot
aplay -l | grep Loopback                                       # card "Loopback" with 8 subdevices
```

(`snd_aloop` and `snd-aloop` are the same module name; the file name doesn't matter as
long as it ends in `.conf`.)

- The container gets the sound devices that exist **when it starts** (`--device=/dev/snd`).
  If you load the module later, restart the container (in VS Code: *Dev Containers:
  Rebuild Container*, or stop and start it).
- Check inside the container: `aplay -l` lists `Loopback`, and `make doctor` reports it.
  `make test-aloop` fails with `no 'Loopback' sound card` otherwise.
- On a desktop host, PipeWire sees the loopback card as an ordinary sound card. Don't pick
  it as your output. To hide it, see the WirePlumber snippet in
  [testing-host.md](testing-host.md).

## What the container provides

- Rust toolchain from `rust-toolchain.toml`, including `rust-analyzer` (for VS Code and
  for Claude Code's `rust-analyzer-lsp` plugin), clippy, rustfmt and CodeLLDB.
- GStreamer 1.26 dev packages and tools, `gstreamer1.0-alsa` (`alsasrc`/`alsasink`),
  `alsa-utils` (`aplay`, `arecord`, `amixer`), the PipeWire packages (not started).
- C++ `snapserver`/`snapclient` 0.31 (Debian), for interop tests only.
- `GST_PLUGIN_PATH=${workspaceFolder}/target/debug`, so freshly built plugins are found.
  The terminals get it, but agent tool shells may not (they don't get `containerEnv`): set
  it explicitly there.
- `--device=/dev/snd`: the host's sound devices, in particular the loopback card. Load it on
  the host first ([Host preparation](#host-preparation-the-loopback-card)). On a host
  without `/dev/snd`, remove that line from `.devcontainer/devcontainer.json`.

## Sound in the container: ALSA on the loopback card

`postCreateCommand` installs [.devcontainer/asoundrc](../.devcontainer/asoundrc) as
`~/.asoundrc`. It makes ALSA's `default` device a **dmix on loopback subdevice 2**, so
`autoaudiosink` (it falls back to `alsasink` when no PulseAudio is running) and the C++
`snapclient` can play, several at once, without any audio server. Subdevices:

| Loopback subdevice | Used by |
|---|---|
| 0 | `make test-aloop` (its own dmix, defined by the test) |
| 2 | ALSA `default` in the container (`~/.asoundrc`) |
| others | free, e.g. `SINK="alsasink device=hw:Loopback,0,3"` |

You can't hear it, but you can record what was played and look at it:

```sh
make listen-all &                                   # runs until killed
arecord -D hw:Loopback,1,2 -f S16_LE -r 48000 -c 2 -d 10 /tmp/out.wav
kill %1
```

Format rule of snd-aloop: both ends of a subdevice must use the same format. The dmix
fixes S16_LE, 48 kHz, stereo, so record with exactly that.

## Gotchas

General ones are in [testing.md](testing.md#gotchas-both-environments).

| Symptom | Cause | Solution |
|---|---|---|
| `curl http://<host-ip>:1780/…` (or `localhost`, `host.containers.internal`) from the container: `Could not connect to server` at once, while the host's daemon answers there (2026-12-04, host test 24) | The container's network couldn't reach ports on the host then (rootless Podman). **On 2026-12-30 it could:** `host.containers.internal:6602` reached the host's MPD (bound to `any`), and a closed port answered "connection refused" at once; the host's LAN address did not answer. Why 2026-12-04 failed is not known (the daemon's HTTP binds IPv4 only, MPD dual-stack) | Try `host.containers.internal` first, read-only requests only; if it fails, run the checks on the host (the user) and read the logs in `target/dlna-logs/` |
| `snapclient`: `Can't open default, error: Host is down` (and `listen-all` stops) | ALSA's `default` points to PipeWire (Debian's `/etc/alsa/conf.d/99-pipewire-default.conf`), and no PipeWire runs | `install -m 0644 .devcontainer/asoundrc ~/.asoundrc` (done by `postCreateCommand` on a rebuild) |
| `autoaudiosink`: `pulsesink … Failed to connect: Connection refused` (warning) | No PulseAudio server; it falls back to `alsasink` | Harmless with `~/.asoundrc` in place |
| `make listen-*` plays nothing audible | There are no speakers in the container | Expected. Record from `hw:Loopback,1,2` (above), or listen on the host |
| `arecord` from the loopback: `read error: Input/output error` or `File descriptor in bad state`, truncated WAV | The playing end closed or changed format; snd-aloop then breaks the capture | Start the capture first, use the dmix format (S16_LE/48000/2), use `-t raw` for analysis |
| `no 'Loopback' sound card` / `/dev/snd missing` | Module not loaded on the host, or container started before it was / without `--device=/dev/snd` | `sudo modprobe snd-aloop` on the host, then rebuild/restart the container. `make doctor` checks it |
| Container doesn't start: `/run/udev: no such file or directory` | The read-only udev mount in `runArgs` needs `/run/udev` on the host | Remove `--volume=/run/udev:/run/udev:ro` from `devcontainer.json` on such hosts |
| `/dev/snd present but not accessible` | Rootless Podman: the host user's ACLs on `/dev/snd/*` apply (`--userns=keep-id`) | Check `getfacl /dev/snd/*` on the host; possibly `--group-add keep-groups` in `runArgs` |
| Claude Code plugins (e.g. `rust-analyzer-lsp`), MCP servers or memory are gone after a rebuild | Before 2026-11-19, `~/.claude` and `~/.claude.json` lived in the container | Now on the named volume `claude-code-config-<id>`, with `CLAUDE_CONFIG_DIR=~/.claude` (so `.claude.json` is there too). To migrate an old container, see below |
| Claude Code says "permission denied" under `~/.claude` | The volume was created owned by root (mount point missing in an older image) | `sudo chown -R vscode: ~/.claude` |
| Claude Code's LSP plugin doesn't work (`Unknown binary 'rust-analyzer'`) | Only the rustup proxy existed, without the component | Now in `rust-toolchain.toml`; `rustup component add rust-analyzer` for an existing container |
| snapcast-rs's own `make check` fails in `astro-dnssd` (`build.rs` panics, `avahi-compat-libdns_sd` not found) | The `snapserver-rs` binary announces itself via Avahi's compat library; its dev files were missing | `libavahi-compat-libdnssd-dev` (in the Dockerfile since 2026-11-19). Our plugins don't need it: they use the pure-Rust `mdns-sd` |
| mDNS: snapsrc finds snapsink (`make test-mdns`), but the C++ snapclient/snapserver find nothing | The container has no `avahi-daemon` (and no system D-Bus), which the C++ peers use | Test discovery with the C++ peers on the host (`docs/testing-host.md`) |
| mDNS: snapsrc connects to a `fe80::…` address and gets no audio | IPv6 link-local addresses need a scope id that mDNS doesn't provide | Fixed 2026-11-19: discovery skips them and waits for an IPv4 or routable IPv6 address |
| gmrender from `target/dlna` doesn't start in the container (libupnp library version) | That build is the host's (linked against the host's `libupnp.so.22`; the container has `.so.17`) | Build gmrender out of tree in a scratch directory for container e2e tests. Never build into `target/dlna` while a host test runs |
| gmrender in the container: libupnp refuses to start on `-I lo` | libupnp won't serve on the loopback interface | Use the container's real interface (e.g. `eno1`), as the earlier DLNA e2e tests did |
| A test media server with Python's `http.server`: playback or seeking fails | `http.server` has no Range support | Serve the media with dms instead |
| A session by hand (`gst-launch-1.0 … snapsrc uri=snapcast-tcp://…/s?control=…`): `Control connection lost, reconnecting … Connection refused`, no `snapcast-session` messages (2026-12-13) | `target/debug`'s snapsink is built without its `control` feature (the tests enable it for themselves) | `cargo build -p gst-plugin-snapsink --features control` |
| `alsasink` (ALSA `default`) hangs in PAUSED, `snd_pcm_hw_open … '/dev/snd/pcmC0D0p' failed (-77): File descriptor in bad state` (2026-12-13) | The dmix on loopback subdevice 2 couldn't open; cause not found | `alsasink device=hw:Loopback,0,3` (a free subdevice, not 0 or 2) |
| `make check` (`clippy`): `the 'cargo-clippy' binary … is not applicable to the 'stable-…' toolchain`, although `rustup component list` shows clippy (2026-12-13, after stable moved to 1.100.1) | The toolchain update left clippy's binary out | `rustup component remove clippy --toolchain stable && rustup component add clippy --toolchain stable` |
| `gst-launch-1.0 "<whole pipeline>"` (one argument): `erroneous pipeline: syntax error`; and `mdns-name=""` as separate arguments makes the next property its value (2026-12-13) | gst-launch quotes arguments that contain spaces, and the shell drops the empty quotes | Separate arguments, with `'mdns-name=""'` as one of them; in scripts a bash array (`"${ARGS[@]}"`) |
| MCP servers (memory, xerj) unreachable | They run on the host and are reached via `host.docker.internal` | See `docs/claude/mcp-*.md` |

### Moving Claude Code's config onto the volume (once)

The volume is empty when it's created, so copy the old config out *before* the first
rebuild with the volume, and back in afterwards. The copy holds credentials and session
history: keep it out of git, and delete it afterwards.

```sh
# before the rebuild, in the old container, from the repo folder:
tar -C ~ -czf claude-migrate.tgz .claude .claude.json && chmod 600 claude-migrate.tgz
# after the rebuild, in the new container, from the repo folder:
tar -C ~ -xzf claude-migrate.tgz
mv ~/.claude.json ~/.claude/.claude.json      # CLAUDE_CONFIG_DIR expects it there
rm claude-migrate.tgz
```

Only the repo folder is mounted from the host. Everything else in the container,
including `/workspaces` itself, is lost on a rebuild. `claude-migrate.tgz` is in
`.gitignore`.

### PipeWire in the container (optional, not recommended)

ALSA is enough for everything above. If you need PipeWire anyway (e.g. to try `SRC=desktop`
or `pipewiresrc`), it can be started privately. Known problems:

- It needs a session D-Bus; realtime scheduling is unavailable (warnings, harmless).
- **WirePlumber finds no sound card**: without the udev database in the container, only
  the `auto_null` dummy sink exists. Add the loopback card by hand (below), or see
  [udev](#udev-and-sound-card-discovery).
- **`pipewiresink` deadlocks on stop** (PipeWire 1.4.2; also with `audiotestsrc`). Use
  `pulsesink`/`autoaudiosink` via pipewire-pulse instead. Only here: on the host
  (PipeWire 1.6.12) it stops cleanly and is the recommended sink (2026-11-28).
- While it runs, `~/.asoundrc`'s `default` is still the plain dmix. Use `pulsesink` or
  `pipewiresink` to go through PipeWire.

```sh
mv ~/.asoundrc ~/.asoundrc.off      # optional: let ALSA default go to PipeWire
dbus-run-session -- sh -c 'pipewire & wireplumber & pipewire-pulse & wait' &
sleep 3
pw-cli create-node adapter '{ factory.name=api.alsa.pcm.sink node.name=aloop-sink
    media.class=Audio/Sink api.alsa.path="hw:Loopback,0,3" audio.rate=48000
    audio.channels=2 audio.position=[FL FR] object.linger=true priority.session=2000 }'
wpctl status                        # the loopback sink should be the default
# record via PipeWire (snd-aloop's own capture end may not match PipeWire's format):
pw-record --target aloop-sink -P stream.capture.sink=true --format s16 /tmp/out.raw
```

Stop it with `pkill -x wireplumber; pkill -x pipewire-pulse; pkill -x pipewire`, and move
`~/.asoundrc` back.

### udev and sound card discovery

WirePlumber (and other libudev users) find sound cards through the **udev database** in
`/run/udev`, which the host's udev daemon fills from kernel events. `libudev` itself is
installed in the container. Installing the `udev` package would not help: a rootless
container doesn't receive the kernel's device events, so a udev daemon in here has
nothing to work with.

Since 2026-11-19, `devcontainer.json` mounts the host's `/run/udev` read-only
(`--volume=/run/udev:/run/udev:ro`). WirePlumber might then discover the loopback card by
itself, which would make the `pw-cli create-node` step above unnecessary. **Not verified
yet.** To check it, start PipeWire as above without `create-node` and look at `wpctl status`.

- On a host without `/run/udev`, the container does not start: remove the line.
- Never add `:z`/`:Z` to that mount: it would relabel a host system directory.
- Even with discovery, the `pipewiresink` deadlock remains. The gain is small, since what
  needs PipeWire (`SRC=desktop`, real speakers) belongs on the host anyway.

### Why not PulseAudio?

Redundant. The `pulsesink` path (what `autoaudiosink` picks when a Pulse server exists)
is already covered by PipeWire's `pipewire-pulse`, and the host runs PipeWire, not
PulseAudio. A real PulseAudio daemon would be easier to start in the container
(`pulseaudio -n -F <file>` with `load-module module-alsa-sink device=hw:Loopback,0,3`, no
D-Bus, no udev). But it would test a setup that neither the host nor the target users
have. ALSA (above) covers what the container needs.
