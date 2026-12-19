gstreamer-snapcast-rs: Snapcast multiroom audio as GStreamer elements
=====================================================================

  snapsink              GStreamer sink: PCM in, a Snapcast stream out (server)
  snapsrc               GStreamer source: a Snapcast stream in, timestamped PCM out
  gst-snapcast-daemon   the shared Snapcast server of a user: snapsink starts it, so
                        that pipelines in several processes share one server
  gst-snapcast-session  plays a media file as a Snapcast session in that server and
                        obeys play/pause/seek (a media server's feeder, e.g. dms)
  dlna-relay            a UPnP control point: other DLNA renderers play what one
                        renderer (the master) plays; needs neither GStreamer nor
                        Snapcast, and keeps rooms exactly in sync with Snapcast sessions
  mpd-follower          a room that plays whenever an MPD partition plays: the stream
                        its output publishes (needs an MPD that publishes streams)

Contents
  lib/gstreamer-1.0/    libgstsnapsink.so, libgstsnapsrc.so
  bin/                  gst-snapcast-daemon, gst-snapcast-session, dlna-relay,
                        mpd-follower
  install.sh            installs them (see ./install.sh --help)
  gst-snapcast-daemon.service
                        the daemon's systemd user unit; install.sh installs it, not
                        enabled: systemctl --user enable --now gst-snapcast-daemon
  dlna-relay.service    an example systemd user unit for dlna-relay (see inside)
  fetch-snapweb.sh      downloads Snapweb, the web UI, to ~/.local/share/snapweb; the daemon
                        serves it on port 1780 (or snapsink http-port/snapweb-dir)
  LICENSE               GPL-3.0

Install (no root):      ./install.sh
  plugins   ~/.local/share/gstreamer-1.0/plugins
  binaries  ~/.local/bin   (must be on PATH, or set GST_SNAPCAST_DAEMON)
  unit      ~/.config/systemd/user
System-wide:            sudo ./install.sh --system
Remove:                 ./install.sh --uninstall   (add --system for a system install)

Needs GStreamer 1.22 or newer (with gst-plugins-base) and a glibc at least as new as
the build machine's; BUILD-INFO says which (the CPU architecture is in the file name).
Nothing else: no C library beyond GStreamer.

Try it
  gst-inspect-1.0 snapsink
  gst-launch-1.0 audiotestsrc is-live=true ! audioconvert ! snapsink         # sender
  gst-launch-1.0 snapsrc ! audioconvert ! autoaudiosink                      # receiver
  dlna-relay list                                                            # renderers
  dlna-relay run "room 1" --all       # every other renderer follows "room 1"

Documentation, paths and troubleshooting: https://github.com/aanno/gstreamer-snapcast-rs
