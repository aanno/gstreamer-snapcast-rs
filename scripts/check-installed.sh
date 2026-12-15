#!/bin/sh
# Warns when the plugins GStreamer loads, or the programs on PATH (the daemon, the
# session tool, dlna-relay, mpd-follower), are older than this
# tree's sources: a `make install` is missing (host test 31, run 1, 2026-12-13: the
# rooms ran a week-old snapsrc and stayed silent). Exit status 0 even then: a
# warning, not an error. Run by `make dlna-build`; `make check-installed` alone.
#
# It asks GStreamer itself which file it loads (GST_PLUGIN_PATH, the per-user and the
# system plugin directory all count), so it also finds an old copy that shadows a
# fresh install.

cd "$(dirname "$0")/.." || exit 0

# The sources a binary is built from: its crate, the shared crates, the lock file and
# the snapcast-rs submodule's crates (or other directories, given after the crate).
newer_source() { # file crate-dir [dirs...]
	file=$1
	shift
	[ $# -gt 1 ] || set -- "$1" crates/gst-snapcast-engine crates/gst-snapcast-common snapcast-rs/crates
	find "$@" Cargo.lock -type f \( -name '*.rs' -o -name Cargo.toml -o -name Cargo.lock \) \
		-newer "$file" -print 2>/dev/null | head -1
}

stale=0
for element in snapsrc snapsink; do
	file=$(LC_ALL=C gst-inspect-1.0 "$element" 2>/dev/null | awk '$1 == "Filename" { print $2; exit }')
	if [ -z "$file" ]; then
		echo "WARNING: GStreamer finds no $element: run 'make install'"
		stale=1
		continue
	fi
	newer=$(newer_source "$file" "crates/gst-plugin-$element")
	if [ -n "$newer" ]; then
		case "$file" in
		"$PWD"/target/debug/*) fix="'make build' (GST_PLUGIN_PATH points at this tree's debug build)" ;;
		"$PWD"/target/*) fix="'make release' (GST_PLUGIN_PATH points into this tree)" ;;
		*) fix="'make install'" ;;
		esac
		echo "WARNING: GStreamer loads $element from $file,"
		echo "         older than the sources (e.g. $newer): run $fix"
		stale=1
	else
		echo "$element: $file (up to date)"
	fi
done

# The programs `make install` puts on PATH, with the sources each is built from.
check_program() { # name hint crate-dir [dirs...]
	name=$1
	hint=$2
	shift 2
	path=$(command -v "$name" 2>/dev/null)
	if [ -z "$path" ]; then
		echo "WARNING: no $name on PATH: run 'make install' (and put ~/.local/bin on PATH)"
		stale=1
	elif [ -n "$(newer_source "$path" "$@")" ]; then
		echo "WARNING: $name on PATH ($path) is older than the sources: run 'make install'$hint"
		stale=1
	else
		echo "$name: $path (up to date)"
	fi
}
check_program gst-snapcast-daemon \
	", then stop the running daemon (pgrep -a gst-snapcast-da; kill <pid>)" \
	crates/gst-snapcast-daemon
# The daemon starts it for each session (dms's items), with snapsink built in.
check_program gst-snapcast-session "" crates/gst-snapcast-session \
	crates/gst-plugin-snapsink crates/gst-snapcast-engine crates/gst-snapcast-common \
	snapcast-rs/crates
check_program dlna-relay "" crates/dlna-relay rupnp
check_program mpd-follower "" crates/mpd-follower crates/mpd-stream-player \
	crates/mpd-partition

# A running daemon keeps the binary it started from: `install` replaces the file (a new
# inode), so the old one shows as "(deleted)" in /proc. dms and the first snapsink start
# a daemon only when none runs, so an old one stays until stopped.
for pid in $(pgrep -x gst-snapcast-da 2>/dev/null); do
	exe=$(readlink "/proc/$pid/exe" 2>/dev/null)
	case "$exe" in
	*" (deleted)") echo "WARNING: the running daemon (pid $pid) is an old build, replaced since it started: stop it (kill $pid)"; stale=1 ;;
	esac
done

[ "$stale" = 0 ] || echo "(A tree just checked out or touched can look newer than an install: 'make install' settles it.)"
exit 0
