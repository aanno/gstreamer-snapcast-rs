//! `dlna-relay`: list renderers, observe a master, or relay it to followers
//! (`docs/dlna/dlna-relay.md`).

use std::process::ExitCode;
use std::time::Duration;

use dlna_relay::discovery::{self, News};
use dlna_relay::group::{Role, Seen, Selection};
use dlna_relay::infer::Settings;
use dlna_relay::master;
use rupnp::Device;
use tokio::sync::watch;
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const USAGE: &str = "\
Usage:
  dlna-relay list [--search-secs N]
  dlna-relay observe <master> [OPTIONS]
  dlna-relay run <master> --follower <renderer> [--follower <renderer> ...] [OPTIONS]
  dlna-relay run <master> --all [--except <renderer> ...] [--follower ...] [OPTIONS]
  dlna-relay --version

OPTIONS: [--poll-ms N] [--seek-threshold-ms N] [--end-margin-ms N] [--search-secs N] [-v]

<master>, <renderer>: a friendly name (case ignored), a UDN or a part of it (8
characters at least), or the description URL (http://...). Once found, a renderer is
known by its UDN.

observe watches the master: it subscribes to its AVTransport events, polls its
position while it plays or pauses (every --poll-ms, default 1000), and logs every
event and every command it deduces (Play, Pause, Stop, EndOfTrack, Seek, SetUri,
...) with the seconds since start. -v also logs the position samples.

run does the same and gives the commands to the followers: the same item (and next
item), Play, Pause, Stop and Seek. The rules are gmrender's relay's: an idle follower
joins (a late one at the master's position), a busy one is left alone, one stopped by
its own control point waits for the master's next item, and one more than 2 s off the
master is sent its position. --all: every renderer but the master follows, and those
that relay themselves (gmrender --relay), as gmrender's --relay does; --except leaves
one out. Renderers are searched again every 60 s (every 5 s
while a follower is missing, and always with --all): a follower not there at the start follows once it
answers, and one that restarts on a new address is found again. A master that isn't
there yet is waited for up to 60 s. Stop with Ctrl-C.";

struct Args {
    command: Command,
    search: Duration,
    verbose: bool,
}

enum Command {
    List,
    /// `observe` (no followers) or `run`.
    Relay {
        master: String,
        followers: Vec<String>,
        /// `--all`, with the `--except` names.
        all: Option<Vec<String>>,
        poll: Duration,
        settings: Settings,
    },
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut it = std::env::args().skip(1);
    let mut search = Duration::from_secs(3);
    let mut verbose = false;
    let mut poll = Duration::from_millis(1000);
    let mut settings = Settings::default();
    let mut command = None;
    let mut master = None;
    let mut followers = Vec::new();
    let mut all = false;
    let mut except = Vec::new();
    let millis = |name: &str, value: Option<String>| -> Result<Duration, String> {
        let value = value.ok_or_else(|| format!("{name} needs a value"))?;
        value
            .parse()
            .map(Duration::from_millis)
            .map_err(|_| format!("{name}: not a number of milliseconds: {value}"))
    };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(None);
            }
            "--version" => {
                println!("dlna-relay {}", dlna_relay::VERSION);
                return Ok(None);
            }
            "-v" | "--verbose" => verbose = true,
            "--search-secs" => search = millis(&arg, it.next().map(|v| format!("{v}000")))?,
            "--poll-ms" => poll = millis(&arg, it.next())?,
            "--seek-threshold-ms" => settings.seek_threshold = millis(&arg, it.next())?,
            "--end-margin-ms" => settings.end_margin = millis(&arg, it.next())?,
            "--follower" => followers.push(
                it.next()
                    .ok_or_else(|| "--follower needs a renderer".to_string())?,
            ),
            "--all" => all = true,
            "--except" => except.push(
                it.next()
                    .ok_or_else(|| "--except needs a renderer".to_string())?,
            ),
            "list" | "observe" | "run" if command.is_none() => command = Some(arg),
            _ if matches!(command.as_deref(), Some("observe" | "run")) && master.is_none() => {
                master = Some(arg)
            }
            _ => return Err(format!("unexpected argument {arg:?}\n\n{USAGE}")),
        }
    }
    if poll.is_zero() {
        return Err("--poll-ms must be more than 0".into());
    }
    let command = match command.as_deref() {
        Some("list") => Command::List,
        Some(name @ ("observe" | "run")) => {
            if name == "run" && followers.is_empty() && !all {
                return Err(format!(
                    "run needs at least one --follower, or --all\n\n{USAGE}"
                ));
            }
            if name == "observe" && (!followers.is_empty() || all) {
                return Err(format!(
                    "observe takes no --follower or --all; use run\n\n{USAGE}"
                ));
            }
            if !except.is_empty() && !all {
                return Err(format!("--except needs --all\n\n{USAGE}"));
            }
            Command::Relay {
                master: master.ok_or_else(|| format!("{name} needs a master\n\n{USAGE}"))?,
                followers,
                all: all.then_some(except),
                poll,
                settings,
            }
        }
        _ => return Err(USAGE.to_string()),
    };
    Ok(Some(Args {
        command,
        search,
        verbose,
    }))
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(Some(args)) => args,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let level = if args.verbose {
        LevelFilter::DEBUG
    } else {
        LevelFilter::INFO
    };
    // -v is for the relay's own logs; the libraries stay at info.
    let filter = Targets::new()
        .with_default(LevelFilter::INFO)
        .with_target("dlna_relay", level);
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer())
        .with(filter)
        .init();

    let result = match args.command {
        Command::List => list(args.search).await,
        Command::Relay {
            master,
            followers,
            all,
            poll,
            settings,
        } => relay(master, followers, all, args.search, poll, settings).await,
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

async fn relay(
    master: String,
    followers: Vec<String>,
    all: Option<Vec<String>>,
    search: Duration,
    poll: Duration,
    settings: Settings,
) -> Result<(), master::BoxError> {
    let except = all.clone().unwrap_or_default();
    let names: Vec<&String> = std::iter::once(&master)
        .chain(&followers)
        .chain(&except)
        .collect();
    for (i, name) in names.iter().enumerate() {
        if names[..i].iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return Err(
                format!("{name} is named twice (as the master, a follower or excepted)").into(),
            );
        }
    }
    let mut selection = Selection::new(&master, &followers);
    if all.is_some() {
        selection = selection.all_except(&except);
    }
    let (urgent, urgent_rx) = watch::channel(true);
    let mut news = discovery::spawn(search, urgent_rx);

    // Renderers named by their description URL are asked directly: they may not
    // answer searches (another subnet).
    let mut found = Vec::new();
    for name in &names {
        if name.starts_with("http://") || name.starts_with("https://") {
            found.push(
                Device::from_url_and_properties(name.parse()?, &[master::RELAY_ELEMENT]).await?,
            );
        }
    }
    // The first search, and the master: waited for as long as the calm search
    // interval (it may be starting too).
    let deadline = tokio::time::Instant::now() + discovery::CALM_INTERVAL;
    let is_master = |selection: &mut Selection, device: &Device| {
        let url = device.url().to_string();
        selection.role(Seen::of(device, &url)) == Role::Master
    };
    let mut master_device = None;
    for device in &found {
        if is_master(&mut selection, device) && master_device.is_none() {
            master_device = Some(device.clone());
        }
    }
    let mut searched = false;
    while !(searched && master_device.is_some()) {
        match tokio::time::timeout_at(deadline, news.recv()).await {
            Ok(Some(News::Renderer(device))) => {
                if is_master(&mut selection, &device) && master_device.is_none() {
                    master_device = Some((*device).clone());
                }
                found.push(*device);
            }
            Ok(Some(News::SearchDone)) => {
                if !searched && master_device.is_none() {
                    tracing::warn!(
                        master,
                        "not found yet: waiting for it up to {:?}",
                        discovery::CALM_INTERVAL
                    );
                }
                searched = true;
            }
            Ok(None) | Err(_) => break,
        }
    }
    let Some(master_device) = master_device else {
        return Err(format!(
            "no renderer named {master:?} answered within {:?} (try `dlna-relay list`)",
            discovery::CALM_INTERVAL
        )
        .into());
    };
    if master::relays_itself(&master_device) {
        return Err(format!(
            "{} relays itself (gmrender --relay): its followers would get every command twice; \
             use one relay",
            master_device.friendly_name()
        )
        .into());
    }
    for name in selection.missing() {
        tracing::warn!(follower = name, "not found yet: it follows once it answers");
    }
    master::run(
        master_device,
        selection,
        found,
        news,
        urgent,
        poll,
        settings,
    )
    .await
}

async fn list(search: Duration) -> Result<(), master::BoxError> {
    let devices = master::discover(search).await?;
    if devices.is_empty() {
        println!("no renderer answered within {search:?}");
    }
    for device in devices {
        let avt = if device.find_service(&master::AV_TRANSPORT).is_none() {
            "  (no AVTransport)"
        } else if master::relays_itself(&device) {
            "  (relays itself: gmrender --relay)"
        } else {
            ""
        };
        println!(
            "{}  {}  {}{avt}",
            device.friendly_name(),
            device.udn(),
            device.url()
        );
    }
    Ok(())
}
