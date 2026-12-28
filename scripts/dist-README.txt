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
  share/snapweb/        Snapweb v0.9.3, the web UI of Snapcast: the daemon serves it on
                        http://<this machine>:1780/ (GPL-3.0, unchanged; source:
                        https://github.com/snapcast/snapweb/tree/v0.9.3)
  units/                systemd user units, installed but not enabled (see inside each):
    gst-snapcast-daemon.service   the daemon, running all the time
    dlna-relay@.service           dlna-relay; the instance is the master renderer
    mpd-follower.service          mpd-follower for the MPD on localhost
  install.sh            installs all of it (see ./install.sh --help)
  uninstall.sh          removes it again
  LICENSE               GPL-3.0

Install (no root):      ./install.sh
  plugins   ~/.local/share/gstreamer-1.0/plugins
  binaries  ~/.local/bin   (must be on PATH, or set GST_SNAPCAST_DAEMON)
  units     ~/.config/systemd/user
  Snapweb   ~/.local/share/snapweb
System-wide:            sudo ./install.sh --system
Remove:                 ./uninstall.sh   (add --system for a system install)

Needs GStreamer 1.22 or newer (with gst-plugins-base) and a glibc at least as new as
the build machine's; BUILD-INFO says which (the CPU architecture is in the file name).
Nothing else: no C library beyond GStreamer.

Try it
  gst-inspect-1.0 snapsink
  gst-launch-1.0 audiotestsrc is-live=true ! audioconvert ! snapsink         # sender
  gst-launch-1.0 snapsrc ! audioconvert ! autoaudiosink                      # receiver
  dlna-relay list                                                            # renderers
  dlna-relay run "room 1" --all       # every other renderer follows "room 1"
  gst-snapcast-daemon --help

Services (systemd --user; their log: journalctl --user -u <unit> -f)
  systemctl --user daemon-reload
  systemctl --user enable --now gst-snapcast-daemon       # the shared server, always on
  systemctl --user enable --now "dlna-relay@$(systemd-escape 'room 1')"
  systemctl --user enable --now mpd-follower              # options: systemctl --user edit mpd-follower
  loginctl enable-linger                                  # optional: also while logged out

Snapweb from another machine: the daemon listens on all interfaces; a firewall on
this machine must let TCP 1780 in (Fedora: sudo firewall-cmd --add-port=1780/tcp,
plus --permanent to keep it). Receivers need 1704/tcp, and mDNS to find the server.

Documentation, paths and troubleshooting: https://github.com/aanno/gstreamer-snapcast-rs
