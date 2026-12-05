# Draft: issue to metaneutrons/snapcast-rs, "Design: the JSON-RPC control API as a library crate"

For the design discussion the maintainer asked for in #82. Our implementation:
aanno/snapcast-rs@9a4c2b4 (a `snapcast-control` crate, about 1,100 lines, half of
them moved from snapserver-rs) and aanno/snapcast-rs@60cb098 (authentication as a
feature `auth`), on `aanno/fixes`, based on 0.18.0. No PR before the maintainer
agrees on the shape. **Posted as issue #98 on 2026-12-05**
(https://github.com/metaneutrons/snapcast-rs/issues/98); the text below is the draft.

---

In #82 you suggested discussing the control crate separately (runtime streams have
an issue of their own, and the player queue is #97). This issue covers the control
crate, plus making authentication optional, which builds on it.

## The use case

An application that embeds `snapcast-server` wants to offer the control API to
controllers (Snapweb, Snapdroid, Home Assistant): volume per client, groups, which
stream a group plays. Today that code lives in the snapserver-rs binary (JSON-RPC
dispatch, notifications, the TCP and HTTP/WebSocket transports, Snapweb's files), so
an embedder has to copy it. In my case:
- a GStreamer sink that serves Snapweb for its embedded server;
- a per-user daemon that runs one server for several applications.

## What I built

**aanno/snapcast-rs@9a4c2b4: a `snapcast-control` library crate.**
- **Moved from snapserver-rs, with history:** `jsonrpc.rs`, `notify.rs`,
  `control.rs` (as `tcp.rs`), `http.rs`, `auth.rs`, and the loop in `main.rs` that
  turned `ServerEvent`s into notifications.
- **`trait SnapControl`:** one method per `ServerCommand` the API needs,
  implemented for `mpsc::Sender<ServerCommand>`. The dispatcher is generic over it,
  so the API can sit in front of a proxy or a mock.
- **`ControlServer`:**
  - `serve_tcp(listener)` and `serve_http(listener, doc_root)` take bound
    listeners, as `SnapServer::serve` does;
  - `forward_events(events, Some(tx))` sends notifications and passes every event
    on to the embedder (`ServerEvent` isn't `Clone`, and the embedder still needs
    e.g. `StreamControl`).
- **Feature `http` (default):** gates axum and tower-http, so TCP-only embedders
  build without an HTTP stack.
- **No behaviour change:** snapcast-server is unchanged, and snapserver-rs behaves
  as before.
- **Tests:** `snapcast-tests/tests/control.rs`, end to end with a real client:
  - notifications over TCP;
  - `Server.GetStatus` and `Client.SetVolume`;
  - WebSocket and HTTP POST;
  - static files.

**aanno/snapcast-rs@60cb098: authentication as a feature `auth` (off by default).**
- **Why:** `jsonwebtoken` brings RSA and elliptic-curve crypto, about 70 crates,
  which embedders without authentication don't need.
- **Same API either way:** `AuthConfig` and the auth functions keep their
  signatures, with or without the feature.
- **Fails closed without the feature:** an enabled config is refused, and
  `validate_bearer` refuses every request.
- **The binary is unchanged:** snapserver-rs enables the feature.

## Questions

1. **A crate, or a module in `snapcast-server` behind a feature?** I chose a crate,
   so the server library stays free of HTTP and JSON-RPC. It adds a crate to
   release-please.
2. **The `SnapControl` trait:** worth it, or should the dispatcher take
   `mpsc::Sender<ServerCommand>` directly? The trait helps tests and proxies, but it
   is one more public surface.
3. **Events:** `forward_events` chains the embedder behind the control API. Would you
   rather make `ServerEvent` `Clone` (or give the server a broadcast channel), so that
   both subscribe independently?
4. **`auth` off by default:** fine for the library? The binary turns it on, so
   nothing changes for its users.
5. **Split:** I can send this in steps:
   1. the move into the crate, unchanged (snapserver-rs uses it);
   2. the trait and the listener-based API;
   3. the `auth` feature.

I'd rebase on the current `main` and follow the new contribution licence. Parts of
the implementation and of this text were written with AI assistance (Claude); I
reviewed and tested them.
