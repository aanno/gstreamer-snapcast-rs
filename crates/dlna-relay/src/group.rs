//! Who is who: which renderer is the master and which follow ([`Selection`]), and the
//! followers' tasks by UDN ([`Group`]). Renderers come from [`crate::discovery`], at the
//! start and later (new ones, and known ones at a new address).

use std::collections::HashMap;

use rupnp::Device;
use tokio::sync::watch;

use crate::follower::{Follower, Handle, Job, MasterView};
use crate::master::relays_itself;
use crate::renderer::UpnpRenderer;

/// How long a part of a UDN must be to name a renderer: shorter ones would match
/// by accident.
const MIN_UDN_PART: usize = 8;

/// A renderer as discovery shows it, for [`Selection::role`].
#[derive(Debug, Clone, Copy)]
pub struct Seen<'a> {
    /// Its friendly name.
    pub name: &'a str,
    /// Its UDN (`uuid:…`).
    pub udn: &'a str,
    /// Its description URL.
    pub url: &'a str,
}

impl<'a> Seen<'a> {
    /// `device` as seen.
    pub fn of(device: &'a Device, url: &'a str) -> Self {
        Seen {
            name: device.friendly_name(),
            udn: device.udn(),
            url,
        }
    }
}

/// What a renderer is to the relay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The master.
    Master,
    /// A follower: `named` with `--follower`, or one of `--all`.
    Follower {
        /// Named on the command line.
        named: bool,
    },
    /// Neither.
    Other,
}

/// A renderer named on the command line, and its UDN once it was found: from then on
/// it is known by that UDN, also at a new address or under a new name.
#[derive(Debug, Clone)]
struct Wanted {
    name: String,
    udn: Option<String>,
}

impl Wanted {
    fn new(name: &str) -> Self {
        Wanted {
            name: name.to_string(),
            udn: None,
        }
    }

    /// Whether the name fits `seen`: its friendly name (case ignored), its UDN or a
    /// part of it ([`MIN_UDN_PART`] characters at least), or its description URL.
    fn names(&self, seen: Seen) -> bool {
        let name = self.name.as_str();
        seen.name.eq_ignore_ascii_case(name)
            || seen.udn == name
            || (name.len() >= MIN_UDN_PART && seen.udn.contains(name))
            || seen.url == name
    }

    /// Whether `seen` is this renderer; the first that fits the name binds it.
    fn is(&mut self, seen: Seen) -> bool {
        match &self.udn {
            Some(udn) if udn == seen.udn => true,
            Some(udn) => {
                if self.names(seen) {
                    tracing::warn!(
                        name = self.name,
                        udn = seen.udn,
                        bound = udn,
                        "names a second renderer: it stays with the first (give a UDN)"
                    );
                }
                false
            }
            None if self.names(seen) => {
                self.udn = Some(seen.udn.to_string());
                true
            }
            None => false,
        }
    }
}

/// The renderers named on the command line: the master and the followers, or all
/// renderers but the master and those excepted (gmrender's `--relay`).
#[derive(Debug, Clone)]
pub struct Selection {
    master: Wanted,
    followers: Vec<Wanted>,
    all: bool,
    except: Vec<Wanted>,
}

impl Selection {
    /// The master `master` and the followers `followers`, each by friendly name, UDN (or
    /// a part of it) or description URL.
    pub fn new(master: &str, followers: &[String]) -> Self {
        Selection {
            master: Wanted::new(master),
            followers: followers.iter().map(|name| Wanted::new(name)).collect(),
            all: false,
            except: Vec::new(),
        }
    }

    /// Every other renderer follows too, but those in `except` (named as in
    /// [`Selection::new`]).
    pub fn all_except(mut self, except: &[String]) -> Self {
        self.all = true;
        self.except = except.iter().map(|name| Wanted::new(name)).collect();
        self
    }

    /// What `seen` is; a renderer that fits a name not found yet binds it.
    pub fn role(&mut self, seen: Seen) -> Role {
        if self.master.is(seen) {
            // Bound too, so it isn't missed forever.
            for wanted in &mut self.followers {
                if wanted.udn.is_none() && wanted.is(seen) {
                    tracing::error!(
                        name = seen.name,
                        "named as the master and as a follower: it is the master"
                    );
                }
            }
            return Role::Master;
        }
        // Every name that fits is bound, so a renderer named twice isn't missed.
        let mut named = false;
        for wanted in &mut self.followers {
            named |= wanted.is(seen);
        }
        let mut excepted = false;
        for wanted in &mut self.except {
            excepted |= wanted.is(seen);
        }
        if named {
            if excepted {
                tracing::warn!(
                    name = seen.name,
                    "named as a follower and excepted: it follows"
                );
            }
            Role::Follower { named: true }
        } else if self.all && !excepted {
            Role::Follower { named: false }
        } else {
            Role::Other
        }
    }

    /// The master's UDN, once it was found.
    pub fn master_udn(&self) -> Option<&str> {
        self.master.udn.as_deref()
    }

    /// Whether every other renderer follows (`--all`): then any new renderer is wanted.
    pub fn is_all(&self) -> bool {
        self.all
    }

    /// The followers named but not found yet.
    pub fn missing(&self) -> impl Iterator<Item = &str> {
        self.followers
            .iter()
            .filter(|f| f.udn.is_none())
            .map(|f| f.name.as_str())
    }
}

/// A follower's task, and the address it was given.
struct Member {
    url: String,
    handle: Handle<UpnpRenderer>,
}

/// The followers, by UDN.
pub struct Group {
    selection: Selection,
    view: watch::Receiver<MasterView>,
    followers: HashMap<String, Member>,
}

impl Group {
    /// The followers of `selection`'s master, which learn its state from `view`. The
    /// master must have been found.
    pub fn new(selection: Selection, view: watch::Receiver<MasterView>) -> Self {
        Group {
            selection,
            view,
            followers: HashMap::new(),
        }
    }

    /// A renderer that is new, or answers at a new address: a follower gets a task, or
    /// its task the new address. Returns the master, if it is the master.
    pub fn offer(&mut self, device: Device) -> Option<Device> {
        let url = device.url().to_string();
        let named = match self.selection.role(Seen::of(&device, &url)) {
            Role::Master => return Some(device),
            Role::Other => return None,
            Role::Follower { named } => named,
        };
        let name = device.friendly_name();
        if relays_itself(&device) {
            // It would pass what it is sent on to its own followers, the master among
            // them maybe.
            if named {
                tracing::error!(
                    follower = name,
                    "relays itself (gmrender --relay): left out"
                );
            } else {
                tracing::info!(
                    renderer = name,
                    "relays itself (gmrender --relay): left out"
                );
            }
            return None;
        }
        let renderer = match UpnpRenderer::new(&device) {
            Ok(renderer) => renderer,
            Err(e) if named => {
                tracing::error!(follower = name, "{e}: left out");
                return None;
            }
            Err(e) => {
                tracing::debug!(renderer = name, "{e}: left out");
                return None;
            }
        };
        match self.followers.get_mut(device.udn()) {
            // The same address: its task handles a restart there.
            Some(member) if member.url == url => {}
            Some(member) => {
                tracing::info!(follower = name, %url, "found at a new address");
                member.url = url;
                member.handle.moved(renderer);
            }
            None => {
                tracing::info!(follower = name, udn = device.udn(), %url, "following");
                let mark_id = self.selection.master_udn().unwrap_or_default();
                let handle = Follower::new(renderer, self.view.clone(), mark_id).spawn();
                self.followers
                    .insert(device.udn().to_string(), Member { url, handle });
            }
        }
        None
    }

    /// Queues `job` for every follower.
    pub fn dispatch(&self, job: &Job) {
        for member in self.followers.values() {
            member.handle.send(job.clone());
        }
    }

    /// Whether a follower is missing: named but not found yet, or not answering. With
    /// `--all` always: a renderer switched on later is wanted too, and should join
    /// within the quick search interval, not the calm one (host test 30, run 2: found
    /// after 52 s, when the master's track was over).
    pub fn missing(&self) -> bool {
        self.selection.is_all()
            || self.selection.missing().next().is_some()
            || self.followers.values().any(|m| m.handle.absent())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen<'a>(name: &'a str, udn: &'a str, url: &'a str) -> Seen<'a> {
        Seen { name, udn, url }
    }

    const KITCHEN: &str = "uuid:11111111-aaaa-0000-0000-000000000001";
    const BATH: &str = "uuid:22222222-bbbb-0000-0000-000000000002";
    const LIVING: &str = "uuid:33333333-cccc-0000-0000-000000000003";

    #[test]
    fn renderers_are_named_by_friendly_name_udn_or_url() {
        let mut s = Selection::new(
            "kitchen",
            &["22222222-bbbb".into(), "http://10.0.0.3:49152/d.xml".into()],
        );
        assert_eq!(s.missing().count(), 2);
        assert_eq!(
            s.role(seen("Kitchen", KITCHEN, "http://10.0.0.1:49152/d.xml")),
            Role::Master
        );
        assert_eq!(
            s.role(seen("Bath", BATH, "http://10.0.0.2:49152/d.xml")),
            Role::Follower { named: true }
        );
        assert_eq!(
            s.role(seen("Living", LIVING, "http://10.0.0.3:49152/d.xml")),
            Role::Follower { named: true }
        );
        assert_eq!(
            s.role(seen("TV", "uuid:44", "http://10.0.0.4:1/d.xml")),
            Role::Other
        );
        assert_eq!(s.missing().count(), 0);
        assert_eq!(s.master_udn(), Some(KITCHEN));
    }

    #[test]
    fn short_udn_parts_name_nothing() {
        let mut s = Selection::new("kitchen", &["2222".into()]);
        assert_eq!(s.role(seen("Bath", BATH, "http://b")), Role::Other);
    }

    /// Once found, a renderer is known by its UDN: at a new address, under a new name.
    #[test]
    fn found_renderers_are_known_by_udn() {
        let mut s = Selection::new("kitchen", &["bath".into()]);
        assert_eq!(
            s.role(seen("Bath", BATH, "http://10.0.0.2:49152/d.xml")),
            Role::Follower { named: true }
        );
        assert_eq!(
            s.role(seen("Bath (renamed)", BATH, "http://10.0.0.2:49153/d.xml")),
            Role::Follower { named: true }
        );
        // Another renderer of the same name stays out.
        assert_eq!(
            s.role(seen("Bath", LIVING, "http://10.0.0.3:49152/d.xml")),
            Role::Other
        );
    }

    /// `--all`: every renderer but the master and those excepted.
    #[test]
    fn all_renderers_follow_but_the_master_and_the_excepted() {
        let mut s = Selection::new("kitchen", &["bath".into()]).all_except(&["living".into()]);
        assert_eq!(s.role(seen("Kitchen", KITCHEN, "http://a")), Role::Master);
        assert_eq!(
            s.role(seen("Bath", BATH, "http://b")),
            Role::Follower { named: true }
        );
        assert_eq!(s.role(seen("Living", LIVING, "http://c")), Role::Other);
        assert_eq!(
            s.role(seen("TV", "uuid:44", "http://d")),
            Role::Follower { named: false }
        );
        // Excepted by UDN once found: also under a new name.
        assert_eq!(s.role(seen("Lounge", LIVING, "http://c2")), Role::Other);
        assert_eq!(s.missing().count(), 0);
        assert!(s.is_all());
        assert!(!Selection::new("kitchen", &[]).is_all());
    }

    #[test]
    fn the_master_isn_t_a_follower() {
        let mut s = Selection::new("kitchen", &["Kitchen".into()]);
        assert_eq!(s.role(seen("Kitchen", KITCHEN, "http://a")), Role::Master);
        assert_eq!(s.missing().count(), 0);
    }
}
