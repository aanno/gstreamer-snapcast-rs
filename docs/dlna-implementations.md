# DLNA/UPNP-AV Implementations

* https://www.linux-magazin.de/ausgaben/2024/04/bitparade/

## Media Server

* [dms](https://github.com/anacrolix/dms)
  + golang
  + ffmpeg as multimedia backend
  + my dms fork: https://github.com/aanno/dms
* [rygel](https://gnome.pages.gitlab.gnome.org/rygel/index.html)
  + GNOME, gobject based
  + C lang
  + also provides an renderer (but no controller)
* [UMS](https://www.universalmediaserver.com/)
  + https://github.com/UniversalMediaServer/UniversalMediaServer
  + https://support.universalmediaserver.com/development/build-instructions
  + java
  + fork with different search: https://github.com/grj1978/ums-dlna-search
* [smolsonic](https://github.com/tsirysndr/smolsonic)
  + Rust / PureScript
  + DLNA and
  + subsonic
  + S3 support
* [gerbera](https://gerbera.io/)
  + https://github.com/gerbera/gerbera
  + C++
* [roadie](https://github.com/sphildreth/roadie) old
  + C#
  + extra UI: https://github.com/sphildreth/roadie-vuejs
  + DLNA and
  + subsonic

### Not tried so far

* [vuio](https://github.com/vuiodev/vuio)
  + rust
  + with web ui
* [RustCast](https://github.com/celoficial/RustCast)
  + rust
  + old, maybe unmaintained

### Stripped down media servers (casters and the like)

* [go2tv](https://github.com/alexballas/go2tv)
  + go lang
  + GUI based on https://github.com/go-gl/glfw (https://www.glfw.org/)
  + many dependencies on (deprecated) X11 (comming from glfw?!?)
* [swyh-rs](https://github.com/dheijl/swyh-rs)
  + Rust
  + UPnP/DLNA/OpenHome based

## Media Renderer

* [gmrender-resurrect](https://github.com/hzeller/gmrender-resurrect)
  + C lang
  + gstreamer as multimedia backend
  + my gmrender fork: https://github.com/aanno/gmrender-resurrect
* [rygel](https://gnome.pages.gitlab.gnome.org/rygel/index.html)
* [PlayerDLNA](https://github.com/ohkey555/PlayerDlna)
  + C#
  + Windows only (portable?)

## Media Controller

There _is_ a shortage of open source DLNA _controllers_.

* [tutanaut](https://www.tutonaut.de/update-mein-upnp-control-point-1-3/)
  + python
  + vibe coding
* [ezUpnp](https://www.eezupnp.de/)
  + PD, but _not_ open source
  + java and eclipse RCP based
  + no source code
* [yaacc](https://github.com/tobexyz/yaacc-code)
  + Java (based on jupnp)
  + also a DLNA server
  + Android app
* [nextcp2](https://github.com/sf666/nextcp2)
  + Java and JS
  + web based

### Controllers _not_ working

* [UpPlay](https://www.lesbonscomptes.com/upplay/index.html)
  + C++ lang
  + uses the libupnpp library
  + AppImage not working on Fedora 45
  + compilation not tried so far
* [muspnp](https://github.com/phpbg/muspnp/)
  + JS lang
  + could not build it on Fedora 45

### Upnp libraries (most often for clients/controllers)

* [jupnp](https://github.com/jupnp/jupnp)
  + Java
  + actively maintained
  + forked from Cling
* [async_upnp_client](https://github.com/StevenLooman/async_upnp_client)
  + Python
  + asynchronously handles UPnP events
* [upnpcast](https://github.com/yinnho/UPnPCast)
  + kotlin

## References

* https://github.com/hzeller/gmrender-resurrect/wiki/Compatibility


# Open Subsonic API based

## Media Server

* [navidrome](https://github.com/navidrome/navidrome)
  + golang / JavaScript
  + web UI
  + this is THE defacto reference
* [gonic](https://github.com/sentriz/gonic)
  + golang
* [lms](https://github.com/epoupon/lms)
  + C++
* [miko.rs](https://github.com/stkevintan/miko.rs)
  + rust
* [tocata](https://tocata.ogarcia.me/)
  + https://github.com/ogarcia/tocata
  + rust
* [qm music](https://github.com/chenqimiao/qm-music)
  + Java
* [airsonic pulse](https://github.com/Airsonic-Pulse/airsonic-pulse)
  + Java
  + airsonic clone
* [jp sonic](https://github.com/jpsonic/jpsonic)
  + Java
  + airsonic clone
* [melodee](https://github.com/melodee-project/melodee-net)
  + C#
  + large library
  + also own api and web UI
* [intertube](https://github.com/guregu/intertube) old
  + golang

## Media Client


# mpd API based

## Media Server

* [rmpd](https://github.com/M0Rf30/rmpd)
  + (pure) rust

## Media Client

* [rmpc](https://github.com/mierak/rmpc)
  + rust
  + terminal UI

# Other Media Solutions

## multi-room audio

* [snapdoc](https://github.com/SnapDogRocks/snapdog)
  + https://snapdog.cc/
  + Rust / TS
* [sonn core](https://github.com/sonn-audio/core)
  + https://sonn-audio.github.io/
  + https://github.com/sonn-audio
  + TS
  + Loxone compatible
  + Home Assistant friendly
* [berry audio](https://www.berryaudio.org/)
  + https://github.com/berry-audio/berryaudio
  + Python
  + facing embedded / Rasp PI
  + Spotify Connect
  + AirPlay 2
  + Bluetooth RX/TX
  + CamillaDSP
  + Internet Radio
  + Multiroom audio
* [beatnik](https://beatnik.audio/)
  + https://github.com/byrdsandbytes/beatnik-pi
  + facing embedded / Rasp PI
* [AmpliPro](https://www.micro-nova.com/amplipro/)
  + C / Python / JS
  + product centered
  + old

## multi-room audio player (mostly AirPlay 1/2)

* [shairport-sync](https://github.com/mikebrady/shairport-sync)
  + C lang
  + https://github.com/mikebrady/shairport-sync/blob/master/AIRPLAY2.md#features-and-limitations
  + timeing: https://github.com/mikebrady/nqptp

## casting

* [fcast](https://docs.fcast.org/)
  + https://github.com/futo-org/fcast
  + rust and other
* [fluxcast](https://fluxcast.dev/)
  + https://github.com/IlyaP358/fluxcast
  + Python
  + wfd is the primary path and the only mode tested as release-ready.
  + dlna works as fallback.
  + cast is experimental and currently not working

## bridges

* [AirConnect](https://github.com/philippe44/AirConnect)
  + C lang
  + detect UPnP/Sonos/Chromecast players
  + create as many virtual AirPlay devices as needed
  + act as a bridge/proxy between AirPlay clients/caster and UPnP/Sonos/Chromecast
