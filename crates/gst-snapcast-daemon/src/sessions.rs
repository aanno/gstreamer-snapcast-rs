//! Sessions: the daemon starts and supervises session helpers
//! (`gst-snapcast-session`, `docs/session-sender.md`) for media servers.
//!
//! A media server sends [`OpenSession`]; the daemon starts a helper that plays the
//! file into the stream, waits for the helper's `ready` line, and answers. A
//! session for a stream whose helper still runs is reused, so a media server that
//! restarts finds its sessions again. A session ends when its helper exits (its
//! idle times, an error); then it is forgotten. The helper runs with its defaults:
//! it also pauses a session nobody has listened to for 5 s and lets it idle
//! (`--unheard-pause`; its listener counts come from this daemon, IPC
//! `Listeners`). The daemon only logs the helper's lines (`event=unheard`). The daemon holds each helper's
//! stdin and never writes to it: if the daemon goes, its helpers go too.
//!
//! The daemon stays GStreamer-free: the helpers bring GStreamer, in their own
//! processes.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use gst_snapcast_engine::ipc::{ErrorKind, IpcError, OpenSession, SessionOpened};

/// The helper's binary name, looked up next to the daemon, then on `PATH`.
pub const HELPER_BINARY: &str = "gst-snapcast-session";

/// The first line of the helper's line protocol that the daemon speaks.
const HELPER_PROTOCOL: &str = "snapcast-session 1";

/// How long [`Sessions::open`] waits for a helper's `ready` line. Below dms's 10 s,
/// so that its answer arrives in time.
const READY_WAIT: Duration = Duration::from_secs(8);

/// How often the watcher checks whether its helper has exited.
const WAIT_POLL: Duration = Duration::from_millis(100);

/// The helper to run: `GST_SNAPCAST_SESSION`, else `gst-snapcast-session` next
/// to this binary (installed together), else from `PATH`.
pub fn default_helper() -> OsString {
    if let Some(helper) = std::env::var_os("GST_SNAPCAST_SESSION").filter(|v| !v.is_empty()) {
        return helper;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(HELPER_BINARY)))
        .filter(|path| path.is_file())
        .map_or_else(|| HELPER_BINARY.into(), PathBuf::into_os_string)
}

/// The helper's executable as [`Command`] would run it: `helper` itself if it
/// contains a `/`, else the first executable file of that name on `PATH`. `None`:
/// there is none, and every session would fail to start.
pub fn find_helper(helper: &OsStr) -> Option<PathBuf> {
    find_executable(helper, std::env::var_os("PATH").as_deref())
}

fn find_executable(name: &OsStr, path_var: Option<&OsStr>) -> Option<PathBuf> {
    let executable = |path: &Path| {
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if name.as_bytes().contains(&b'/') {
        let path = Path::new(name);
        return executable(path).then(|| path.to_path_buf());
    }
    std::env::split_paths(path_var?)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(name))
        .find(|candidate| executable(candidate))
}

#[derive(Debug, Clone, PartialEq)]
enum State {
    Starting,
    Ready,
    Failed(String),
}

/// One helper and what it reported.
struct Session {
    pid: u32,
    state: Mutex<State>,
    changed: Condvar,
    /// Set to make the watcher kill the helper (it spoke another protocol).
    kill: AtomicBool,
    /// Never written to: it closes when the daemon exits, and the helper ends.
    _stdin: Option<ChildStdin>,
}

impl Session {
    fn set(&self, state: State) {
        let mut current = self.state.lock().unwrap();
        // The first outcome counts: a helper that was ready and then exits is
        // simply gone (the map forgets it).
        if *current == State::Starting {
            *current = state;
            self.changed.notify_all();
        }
    }
}

/// The running sessions, by stream name.
pub struct Sessions {
    helper: OsString,
    running: Mutex<HashMap<String, Arc<Session>>>,
}

fn failed(message: impl Into<String>) -> IpcError {
    IpcError {
        kind: ErrorKind::SessionFailed,
        message: message.into(),
    }
}

impl Sessions {
    /// Sessions whose helpers are `helper` (see [`default_helper`]).
    pub fn new(helper: OsString) -> Arc<Self> {
        Arc::new(Self {
            helper,
            running: Mutex::new(HashMap::new()),
        })
    }

    /// Open the session `request` asks for, or join the running one, and wait
    /// (bounded) until its stream exists.
    pub fn open(self: &Arc<Self>, request: &OpenSession) -> Result<SessionOpened, IpcError> {
        // Both go to the helper as arguments: no option lookalikes.
        if request.stream.is_empty() || request.stream.starts_with('-') {
            return Err(IpcError {
                kind: ErrorKind::InvalidConfig,
                message: format!("invalid stream name '{}'", request.stream),
            });
        }
        if !(Path::new(&request.path).is_absolute() || request.path.contains("://")) {
            return Err(IpcError {
                kind: ErrorKind::InvalidConfig,
                message: format!("not an absolute path or a URI: '{}'", request.path),
            });
        }
        let (session, reused) = {
            let mut running = self.running.lock().unwrap();
            let reusable = running
                .get(&request.stream)
                .filter(|s| !matches!(*s.state.lock().unwrap(), State::Failed(_)))
                .cloned();
            match reusable {
                Some(session) => (session, true),
                None => {
                    let session = self.spawn(request)?;
                    running.insert(request.stream.clone(), Arc::clone(&session));
                    (session, false)
                }
            }
        };
        if reused {
            tracing::info!(stream = %request.stream, pid = session.pid, "Session reused");
        }
        let deadline = Instant::now() + READY_WAIT;
        let mut state = session.state.lock().unwrap();
        while *state == State::Starting {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(failed(format!(
                    "session {}: the helper isn't ready after {READY_WAIT:?}",
                    request.stream
                )));
            }
            state = session.changed.wait_timeout(state, left).unwrap().0;
        }
        match &*state {
            State::Ready => Ok(SessionOpened {
                stream: request.stream.clone(),
                pid: session.pid,
                reused,
            }),
            State::Failed(message) => Err(failed(message.clone())),
            State::Starting => unreachable!(),
        }
    }

    /// Start a helper for `request`, with threads that read its output and wait
    /// for its end.
    fn spawn(self: &Arc<Self>, request: &OpenSession) -> Result<Arc<Session>, IpcError> {
        let stream = request.stream.clone();
        let mut command = Command::new(&self.helper);
        command
            .arg("--paused")
            .arg("--port")
            .arg(request.port.to_string())
            .arg("--control-port")
            .arg(request.control_tcp_port.to_string())
            .arg(&request.path)
            .arg(&stream);
        // Last, so that the arguments before keep their places (older helpers
        // refuse it: the session then fails, with the helper's error).
        if let Some(url) = &request.url {
            command.arg("--item-url").arg(url);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                failed(format!(
                    "cannot start {} ({e}); install it next to the daemon, or set \
                     GST_SNAPCAST_SESSION",
                    Path::new(&self.helper).display()
                ))
            })?;
        let pid = child.id();
        tracing::info!(stream = %stream, pid, path = %request.path, "Session opening");
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let session = Arc::new(Session {
            pid,
            state: Mutex::new(State::Starting),
            changed: Condvar::new(),
            kill: AtomicBool::new(false),
            _stdin: child.stdin.take(),
        });
        let threads = [
            stdout.map(|out| {
                let (session, stream) = (Arc::clone(&session), stream.clone());
                spawn_named("gst-snapcast-daemon-session-out", move || {
                    read_protocol(out, &stream, &session)
                })
            }),
            stderr.map(|err| {
                let stream = stream.clone();
                spawn_named("gst-snapcast-daemon-session-err", move || {
                    log_lines(err, &stream)
                })
            }),
        ];
        if threads.iter().flatten().any(Result::is_err) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(failed("cannot start the session's threads"));
        }
        let (sessions, watched) = (Arc::clone(self), Arc::clone(&session));
        let watcher = spawn_named("gst-snapcast-daemon-session-wait", move || {
            sessions.watch(child, &stream, &watched)
        });
        if watcher.is_err() {
            return Err(failed("cannot start the session's watcher"));
        }
        Ok(session)
    }

    /// Wait for the helper's end; then forget its session.
    fn watch(&self, mut child: Child, stream: &str, session: &Arc<Session>) {
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(stream, error = %e, "Session helper: cannot wait for it");
                    break None;
                }
            }
            if session.kill.swap(false, Ordering::Relaxed) {
                let _ = child.kill();
            }
            std::thread::sleep(WAIT_POLL);
        };
        let status = status.map_or_else(|| "unknown".to_owned(), |s| s.to_string());
        session.set(State::Failed(format!(
            "session {stream}: the helper ended before it was ready ({status})"
        )));
        tracing::info!(stream, pid = session.pid, %status, "Session closed");
        let mut running = self.running.lock().unwrap();
        if running.get(stream).is_some_and(|s| Arc::ptr_eq(s, session)) {
            running.remove(stream);
        }
    }

    /// The streams with a running helper (for tests and logs).
    pub fn streams(&self) -> Vec<String> {
        self.running.lock().unwrap().keys().cloned().collect()
    }
}

fn spawn_named(
    name: &str,
    f: impl FnOnce() + Send + 'static,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().name(name.into()).spawn(f)
}

/// Read the helper's protocol lines until its stdout closes.
fn read_protocol(out: impl std::io::Read, stream: &str, session: &Session) {
    let mut lines = BufReader::new(out).lines();
    match lines.next() {
        Some(Ok(first)) if first == HELPER_PROTOCOL => {}
        other => {
            let said = other.and_then(Result::ok).unwrap_or_default();
            session.set(State::Failed(format!(
                "session {stream}: the helper says {said:?}, not {HELPER_PROTOCOL:?}"
            )));
            session.kill.store(true, Ordering::Relaxed);
            return;
        }
    }
    for line in lines.map_while(Result::ok) {
        let (word, text) = line.split_once(' ').unwrap_or((&line, ""));
        match word {
            "ready" => {
                tracing::info!(stream, "Session ready");
                session.set(State::Ready);
            }
            "error" => {
                tracing::warn!(stream, error = text, "Session helper failed");
                session.set(State::Failed(format!("session {stream}: {text}")));
            }
            _ => tracing::info!(stream, event = %line, "Session"),
        }
    }
}

/// Log the helper's free text (its stderr) until it closes.
fn log_lines(err: impl std::io::Read, stream: &str) {
    for line in BufReader::new(err).lines().map_while(Result::ok) {
        tracing::info!(stream, helper = %line, "Session");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_executable_like_command() {
        let dir = std::env::temp_dir().join(format!("gst-snapcast-find-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let helper = dir.join(HELPER_BINARY);
        std::fs::write(&helper, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let plain = dir.join("not-executable");
        std::fs::write(&plain, "").unwrap();
        std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o644)).unwrap();
        let path_var = std::env::join_paths(["/nonexistent".as_ref(), dir.as_path()]).unwrap();

        let name = OsStr::new(HELPER_BINARY);
        assert_eq!(find_executable(name, Some(&path_var)), Some(helper.clone()));
        assert_eq!(
            find_executable(name, Some(OsStr::new("/nonexistent"))),
            None
        );
        assert_eq!(find_executable(name, None), None);
        assert_eq!(
            find_executable(helper.as_os_str(), None),
            Some(helper.clone())
        );
        assert_eq!(find_executable(plain.as_os_str(), Some(&path_var)), None);
        assert_eq!(
            find_executable(OsStr::new("not-executable"), Some(&path_var)),
            None
        );
        assert_eq!(find_executable(dir.as_os_str(), None), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
