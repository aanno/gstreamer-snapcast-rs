.PHONY: help check-installed setup check fmt fmt-fix clippy test doc build release inspect submodule \
	dist dlna-build dlna-session install uninstall install-system uninstall-system test-interop test-aloop test-aloop-shared test-endurance test-mdns doctor \
	listen-send listen-recv listen-cpp-client listen-cpp-server listen-pair listen-all listen-show

PLUGIN_PATH := $(CURDIR)/target/debug
PLUGINS := libgstsnapsink.so libgstsnapsrc.so
DAEMON := gst-snapcast-daemon
# Installed and shipped binaries: the daemon, the session tool (dms's session
# feeder, docs/session-sender.md), the DLNA relay and the MPD follower (README-mpd.md).
BINS := $(DAEMON) gst-snapcast-session dlna-relay mpd-follower
RELEASE_DIR := $(CURDIR)/target/release

# Per-user GStreamer plugin directory (scanned automatically, no root needed).
PLUGIN_DIR ?= $(HOME)/.local/share/gstreamer-1.0/plugins
# System plugin directory as reported by GStreamer itself
# (Fedora: /usr/lib64/gstreamer-1.0, Debian: /usr/lib/<triplet>/gstreamer-1.0).
SYSTEM_PLUGIN_DIR ?= $(shell pkg-config --variable=pluginsdir gstreamer-1.0 2>/dev/null)
# Where the daemon goes: snapsink starts it from PATH (or GST_SNAPCAST_DAEMON).
BIN_DIR ?= $(HOME)/.local/bin
SYSTEM_BIN_DIR ?= /usr/local/bin
# The daemon's systemd user unit (installed, not enabled; scripts/gst-snapcast-daemon.service).
UNIT := gst-snapcast-daemon.service
UNIT_DIR ?= $(or $(XDG_CONFIG_HOME),$(HOME)/.config)/systemd/user

# A plain `make` prints the targets: it used to run `setup`, the first target, and
# looked like a build (host test 31, run 1: the rooms ran an old snapsrc).
.DEFAULT_GOAL := help

## This list (each target's first `##` line)
help:
	@echo "Targets (details: the comments in the Makefile, docs/development.md):"
	@awk '/^## / { if (!doc) doc = substr($$0, 4); next } \
		/^$$/ { doc = ""; next } \
		/^[a-z][a-z-]*:([^=]|$$)/ { if (doc) { t = $$1; sub(/:.*/, "", t); printf "  %-18s %s\n", t, doc }; doc = "" }' \
		$(MAKEFILE_LIST)
	@echo "After a change: 'make install' (plugins, daemon, session tool, dlna-relay, mpd-follower); 'make dlna-build' builds the DLNA forks."

## Warn if the plugins GStreamer loads, or the daemon on PATH, are older than the sources
check-installed:
	@scripts/check-installed.sh

## First-time setup: git hooks here and in the snapcast-rs submodule (.githooks:
## Conventional Commits, fmt on commit, `make check` on push)
setup:
	git config core.hooksPath .githooks
	$(MAKE) -C snapcast-rs setup
	@echo "Git hooks configured (this repo and snapcast-rs)"

## Run all checks (fmt, clippy, tests, docs)
check: fmt clippy test doc

fmt:
	cargo fmt --all -- --check

fmt-fix:
	cargo fmt --all

clippy:
	cargo clippy --workspace --all-targets -- -D warnings
	# snapsink as shipped (no control API) and without the daemon client (Android)
	cargo clippy -p gst-plugin-snapsink --lib -- -D warnings
	cargo clippy -p gst-plugin-snapsink --lib --no-default-features -- -D warnings

test:
	cargo test --workspace

doc:
	RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps

## Debug build of the workspace (target/debug; GST_PLUGIN_PATH for tests by hand)
build:
	cargo build --workspace

# Each crate on its own: in one workspace build Cargo would merge the features of
# all crates, and snapsink would get the daemon's control API (HTTP, auth).
# SNAPSINK_FEATURES: extra snapsink features, e.g. `control` for the control API in
# mode embedded (in modes auto/shared the daemon serves it).
SNAPSINK_FEATURES ?=
## Release build of the shipped crates (target/release); 'make install' installs it
release:
	cargo build --release -p gst-plugin-snapsink $(if $(SNAPSINK_FEATURES),--features $(SNAPSINK_FEATURES))
	cargo build --release -p gst-plugin-snapsrc
	cargo build --release -p gst-snapcast-daemon
	cargo build --release -p gst-snapcast-session
	cargo build --release -p dlna-relay
	cargo build --release -p mpd-follower

## A tarball for users: plugins, daemon, session tool, DLNA relay, MPD follower, install.sh, README.txt,
## the daemon's systemd user unit and an example one for the relay (target/dist/<name>.tar.gz).
## Unpack it and run ./install.sh (no root) or sudo ./install.sh --system.
DIST_VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
DIST_COMMIT = $(shell git rev-parse --short HEAD)$(shell git diff --quiet HEAD -- || echo -dirty)
DIST_NAME = gstreamer-snapcast-rs-$(DIST_VERSION)-$(DIST_COMMIT)-linux-$(shell uname -m)
DIST_DIR := $(CURDIR)/target/dist
DIST_STAGE = $(DIST_DIR)/$(DIST_NAME)
dist: release
	install -d $(DIST_STAGE)/lib/gstreamer-1.0 $(DIST_STAGE)/bin
	install -m 0755 $(addprefix $(RELEASE_DIR)/,$(PLUGINS)) $(DIST_STAGE)/lib/gstreamer-1.0/
	install -m 0755 $(addprefix $(RELEASE_DIR)/,$(BINS)) $(DIST_STAGE)/bin/
	install -m 0755 scripts/dist-install.sh $(DIST_STAGE)/install.sh
	install -m 0755 scripts/fetch-snapweb.sh $(DIST_STAGE)/
	install -m 0644 scripts/dist-README.txt $(DIST_STAGE)/README.txt
	install -m 0644 scripts/dlna-relay.service $(DIST_STAGE)/
	install -m 0644 scripts/$(UNIT) $(DIST_STAGE)/
	install -m 0644 LICENSE $(DIST_STAGE)/
	scripts/dist-build-info.sh "$(DIST_VERSION)" "$(DIST_COMMIT)" "$(SNAPSINK_FEATURES)" > $(DIST_STAGE)/BUILD-INFO
	tar -C $(DIST_DIR) -czf $(DIST_STAGE).tar.gz $(DIST_NAME)
	@echo "Packed $(DIST_STAGE).tar.gz"

## Show what GStreamer sees of the freshly built plugins
inspect: build
	GST_PLUGIN_PATH=$(PLUGIN_PATH) gst-inspect-1.0 snapsink
	GST_PLUGIN_PATH=$(PLUGIN_PATH) gst-inspect-1.0 snapsrc

## Fetch / update the snapcast-rs submodule to the recorded commit
submodule:
	git submodule update --init --recursive

## Install the release plugins (into PLUGIN_DIR), the shared server daemon, the
## session tool and the DLNA relay (into BIN_DIR, which must be on PATH for snapsink
## to start the daemon) for the current user, and the daemon's systemd user unit
## (into UNIT_DIR, not enabled)
install: release
	install -d $(PLUGIN_DIR) $(BIN_DIR) $(UNIT_DIR)
	install -m 0755 $(addprefix $(RELEASE_DIR)/,$(PLUGINS)) $(PLUGIN_DIR)/
	install -m 0755 $(addprefix $(RELEASE_DIR)/,$(BINS)) $(BIN_DIR)/
	sed 's|@BIN_DIR@|$(BIN_DIR)|' scripts/$(UNIT) > $(UNIT_DIR)/$(UNIT)
	@echo "Installed into $(PLUGIN_DIR) and $(BIN_DIR). Check with: make doctor"
	@echo "The daemon as a service (optional): systemctl --user daemon-reload && systemctl --user enable --now $(DAEMON)"
	@case ":$$PATH:" in *":$(BIN_DIR):"*) ;; *) echo "Note: $(BIN_DIR) is not on PATH, so snapsink cannot start $(DAEMON) (extend PATH or set GST_SNAPCAST_DAEMON)";; esac

uninstall:
	rm -f $(addprefix $(PLUGIN_DIR)/,$(PLUGINS)) $(addprefix $(BIN_DIR)/,$(BINS)) $(UNIT_DIR)/$(UNIT)

## System-wide install. Build as yourself first: make release && sudo make install-system
install-system:
	@test -n "$(SYSTEM_PLUGIN_DIR)" || { echo "cannot find the GStreamer plugins dir (pkg-config)"; exit 1; }
	@for f in $(PLUGINS) $(BINS); do test -f $(RELEASE_DIR)/$$f || { echo "$$f missing: run 'make release' first (not as root)"; exit 1; }; done
	install -m 0755 $(addprefix $(RELEASE_DIR)/,$(PLUGINS)) $(SYSTEM_PLUGIN_DIR)/
	install -m 0755 $(addprefix $(RELEASE_DIR)/,$(BINS)) $(SYSTEM_BIN_DIR)/

uninstall-system:
	@test -n "$(SYSTEM_PLUGIN_DIR)" || { echo "cannot find the GStreamer plugins dir (pkg-config)"; exit 1; }
	rm -f $(addprefix $(SYSTEM_PLUGIN_DIR)/,$(PLUGINS)) $(addprefix $(SYSTEM_BIN_DIR)/,$(BINS))

## Interop tests against the reference C++ snapclient/snapserver
## (override the binaries with SNAPCLIENT=... SNAPSERVER=...)
test-interop:
	cargo test -p gst-plugin-snapsink --test interop_cpp -- --ignored
	cargo test -p gst-plugin-snapsrc --test interop_cpp -- --ignored

## Timing tests on the snd-aloop loopback card (F2): two receivers, offset and drift.
## Needs snd-aloop, amixer and (for the C++ cases) snapclient. One test at a time:
## they share loopback subdevice 0. See docs/testing.md.
test-aloop:
	cargo test -p gst-plugin-snapsrc --test aloop -- --ignored --test-threads=1 --nocapture \
		--skip aloop_endurance

## The same timing tests with the sender in the shared server daemon (ALOOP_SENDER_MODE=shared):
## the daemon from this tree, autospawned with a runtime directory of its own
## (target/aloop-runtime; its daemon.log stays there for reading).
ALOOP_RUNTIME_DIR := $(CURDIR)/target/aloop-runtime
test-aloop-shared:
	cargo build -p gst-snapcast-daemon
	install -d -m 0700 $(ALOOP_RUNTIME_DIR)
	XDG_RUNTIME_DIR=$(ALOOP_RUNTIME_DIR) GST_SNAPCAST_DAEMON=$(PLUGIN_PATH)/$(DAEMON) \
	GST_SNAPCAST_DAEMON_HTTP_PORT=none ALOOP_SENDER_MODE=shared \
		cargo test -p gst-plugin-snapsrc --test aloop -- --ignored --test-threads=1 --nocapture \
		--skip aloop_endurance

## F3: snapsrc + C++ snapclient for ENDURANCE_MINUTES (default 60) on snd-aloop; one CSV
## row per window (target/endurance-*.csv). Same needs as test-aloop. See docs/testing.md.
test-endurance:
	cargo test -p gst-plugin-snapsrc --test aloop -- --ignored --exact aloop_endurance --nocapture

## mDNS: snapsrc without a host finds a snapsink (needs multicast on the network)
test-mdns:
	cargo test -p gst-plugin-snapsrc --test mdns -- --ignored

## DLNA PoC (docs/dlna/dlna-design.md): build the dms and gmrender-resurrect forks into
## target/dlna. The session tool and dlna-relay come from 'make install' (on PATH), like
## the daemon; this target checks that they are up to date.
## Needs Go, libupnp (Debian libupnp-dev, Fedora libupnp-devel), autotools and the
## GStreamer development files.
## GMR_CPPFLAGS: extra preprocessor flags for gmrender, e.g.
##   make dlna-build GMR_CPPFLAGS=-DENABLE_ACTION_LOGGING   (log every UPnP request)
## A plain `make dlna-build` builds without them again.
DLNA_DIR := $(CURDIR)/target/dlna
dlna-build:
	cd dlna/dms && go build -o $(DLNA_DIR)/dms .
	@test ! -f dlna/gmrender-resurrect/config.status || { echo "dlna/gmrender-resurrect was configured in place (a build by hand there);" \
		"make dlna-build builds out of tree: run 'make distclean' in dlna/gmrender-resurrect first"; exit 1; }
	cd dlna/gmrender-resurrect && { test configure -nt configure.ac || ./autogen.sh; }
	# The build tree records absolute paths (configure, and the dependency files in
	# src/.deps). target/ is shared by the devcontainer (/workspaces/...) and the host
	# (another path), so a tree configured for the other checkout is wiped, not reused:
	# reconfiguring alone kept the old .deps ("No rule to make target .../main.c").
	# GMR_CPPFLAGS (e.g. -DENABLE_ACTION_LOGGING: log every UPnP request) is kept in a
	# stamp file; a change wipes the tree as well, so every file is built with the flags.
	@grep -qF -- "srcdir='$(CURDIR)/dlna/gmrender-resurrect'" $(DLNA_DIR)/gmrender-build/config.status 2>/dev/null && \
		grep -qF -- '--prefix=$(DLNA_DIR)/gmrender' $(DLNA_DIR)/gmrender-build/config.status && \
		test "$$(cat $(DLNA_DIR)/gmrender-build/.gmr-cppflags 2>/dev/null)" = "$(GMR_CPPFLAGS)" || \
		{ echo "gmrender: configuring $(DLNA_DIR)/gmrender-build afresh"; rm -rf $(DLNA_DIR)/gmrender-build; }
	install -d $(DLNA_DIR)/gmrender-build
	printf '%s\n' "$(GMR_CPPFLAGS)" > $(DLNA_DIR)/gmrender-build/.gmr-cppflags
	# Installed into target/dlna/gmrender (not run from the build tree): gmrender serves
	# its icons from <prefix>/share, and control points may skip a renderer whose icons fail.
	cd $(DLNA_DIR)/gmrender-build && \
		{ test -f config.status || \
		  $(CURDIR)/dlna/gmrender-resurrect/configure --prefix=$(DLNA_DIR)/gmrender \
		    $(if $(GMR_CPPFLAGS),CPPFLAGS="$(GMR_CPPFLAGS)"); } && \
		$(MAKE) && $(MAKE) install
	ln -sf gmrender/bin/gmediarender $(DLNA_DIR)/gmediarender
	@# Links of earlier builds: the installed programs are the ones to run (2026-12-13).
	@rm -f $(DLNA_DIR)/gst-snapcast-session $(DLNA_DIR)/dlna-relay
	@echo "Built $(DLNA_DIR)/dms and $(DLNA_DIR)/gmediarender"
	@# The rooms load the installed plugins, the daemon starts the installed session
	@# tool, and the relay runs from PATH: not this tree's (host test 31, run 1).
	@scripts/check-installed.sh

## DLNA PoC: a file as a Snapcast session that obeys play/pause/seek (stands in for dms
## until it feeds sessions): SESSION_FILE, STREAM (default), PORT (1704; control: PORT+1).
SESSION_FILE ?= assets/audio/freejazz_medley.flac
dlna-session:
	cargo run --release -p gst-snapcast-session -- --port $(or $(PORT),1704) \
		"$(SESSION_FILE)" $(or $(STREAM),default)

## Report tools, elements and sound devices needed for building and testing
doctor:
	@scripts/doctor.sh $(PLUGIN_DIR)

## Listening tests (see scripts/listen.sh for SRC, HOST, PORT, CODEC, BUFFER_MS, ...).
## They use the installed plugins; LOCAL=1 uses a fresh release build from this tree instead.
ifeq ($(LOCAL),1)
LISTEN_ENV := GST_PLUGIN_PATH=$(RELEASE_DIR) GST_SNAPCAST_DAEMON=$(RELEASE_DIR)/$(DAEMON)
LISTEN_DEPS := release
endif

listen-send listen-recv listen-cpp-client listen-cpp-server listen-pair listen-all: $(LISTEN_DEPS)
	$(LISTEN_ENV) scripts/listen.sh $(patsubst listen-%,%,$@)

## Print the commands a listening test runs, with notes, without running them (WHAT=send|recv|...)
listen-show:
	@$(LISTEN_ENV) scripts/listen.sh show $(or $(WHAT),all)
