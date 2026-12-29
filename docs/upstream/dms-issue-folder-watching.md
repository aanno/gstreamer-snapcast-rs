# Draft: issue to anacrolix/dms, "Design: watch the media folders instead of waiting for -browseCacheTTL"

For PR 5 of the branch `aanno/upstream-fixes` in `dlna/dms` (on upstream's master
`9472fa7`, v1.9.1). PRs 1 to 4 are on that branch, one PR per commit
(`docs/upstream-prs.md`, dms). This one needs a new dependency and a design decision,
so I ask first, and open a PR only when the maintainer agrees on the shape. **Not
posted yet**; the text below is the draft. The user writes and posts the final text.

Post it after PR 3 (the browse cache) is merged or at least seen, as the issue builds
on it. Replace the `<PR 3>` and `<PR 4>` placeholders with the PR numbers.

---

## The problem

On a large library, browsing is slow because dms reads the file system again for
every Browse request. On my library (800 artist folders, 1,200 albums, 12,000 tracks,
on a network mount) a root Browse took 31 s with `RequestedCount=0` and 17 s with
`RequestedCount=50`. BubbleUPnP gave up before the answer arrived.

<PR 3> adds `-browseCacheTTL` (default 5 minutes): dms keeps what browsing finds in a
folder (its entries, child counts, whether it has anything playable). Once an entry
expires, it is answered from what was kept and read again in the background; a change
found that way also refreshes the folders above it. <PR 4> probes only the items of
the requested page.

What's left: a change shows only after up to `-browseCacheTTL`, and dms reads all
browsed folders again every TTL, even when nothing changed. On a local disk a watcher
would see the change at once and make the periodic reads unnecessary.

## The idea

Watch the folders that are in the browse cache, and expire a folder's entries (and
those of the folders above it, as the background refresh already does) when an event
for it arrives. Without a watcher, or where it can't work, the TTL stays as it is.

- **Library:** [fsnotify](https://github.com/fsnotify/fsnotify). It depends only on
  `golang.org/x/sys`, which dms already uses.
- **What is watched:** only folders that are in the cache, i.e. that someone
  browsed, not the whole tree. A folder's watch goes away when its cache entries are
  pruned. inotify and fsnotify don't watch recursively anyway, so it is one watch per
  folder.
- **Events:** a create, remove or rename in a folder expires that folder's entries
  and those of its ancestors (the child counts and "has anything playable" depend on
  it). A write to a file expires the folder too, since the probe result is keyed on
  the modification time anyway.
- **Overflow:** when the kernel's queue overflows (`fsnotify.ErrEventOverflow`),
  expire the whole cache.
- **Symlinks:** a symlinked folder delivers events for its real path. Map them back,
  or simply leave symlinked folders on the TTL. I'd start with the latter.

## Where it doesn't work

- **Network mounts** (NFS, SMB/CIFS, sshfs): inotify sees only the changes made on
  this machine, not those made on the server or by other clients. That's my case.
  There the TTL stays the right tool, perhaps with a longer value.
- **macOS:** fsnotify uses kqueue there. Its README says that kqueue needs an open
  file descriptor per watched file, so a folder with five files takes six. With the
  default limit of 256 open files, that doesn't scale to a music library.
- **Windows:** fsnotify uses `ReadDirectoryChangesW`. I haven't checked how it
  behaves with many watched folders.
- **inotify's limit:** `fs.inotify.max_user_watches`. Since Linux 5.11 the default
  grows with the RAM (up to about a million watches). Before, it was 8,192, which
  is shared by all processes of the user. When adding a watch fails, the folder
  stays on the TTL, with one log line.

## The option

```
-watch auto|on|off   (default auto)
```

- `off`: as today, the TTL only.
- `on`: watch every cached folder, even where it can't see all changes.
- `auto`: on Linux, watch unless the folder is on a network file system (`statfs`'s
  `f_type`: NFS, SMB/CIFS, FUSE, …). Elsewhere `off` to start with, because of
  kqueue's file descriptors on macOS and my uncertainty about Windows.

With a working watch, `-browseCacheTTL` could be much longer for that folder, as a
safety net only. Or the background refresh could be skipped while the watch is
alive.

## Questions

1. Is a new dependency (fsnotify) acceptable, or would you rather keep dms
   dependency-free here and live with the TTL?
2. Is `-watch auto|on|off` the right interface, or would you prefer a boolean flag
   and no detection of network mounts?
3. Should a watched folder skip the periodic refresh entirely, or keep a long TTL as a
   safety net?
4. Linux only at first, and other platforms later if someone needs them?

If you agree on a shape, I'd send a PR with tests on a temporary folder (create,
remove, rename, overflow simulated), Linux only to start.
