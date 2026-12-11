//! `dlna-relay`: list renderers, observe a master, or relay it to followers
//! (`docs/dlna-relay.md`).

use std::process::ExitCode;
use std::time::Duration;

use dlna_relay::infer::Settings;
use dlna_relay::master;
use dlna_relay::renderer::UpnpRenderer;
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const USAGE: &str = "\
Usage:
  dlna-relay list [--search-secs N]
  dlna-relay observe <master> [OPTIONS]
  dlna-relay run <master> --follower <renderer> [--follower <renderer> ...] [OPTIONS]
  dlna-relay --version

OPTIONS: [--poll-ms N] [--seek-threshold-ms N] [--end-margin-ms N] [--search-secs N] [-v]

<master>, <renderer>: a friendly name (case ignored), a UDN or a unique part of it,
or the description URL (http://...).

observe watches the master: it subscribes to its AVTransport events, polls its
position while it plays or pauses (every --poll-ms, default 1000), and logs every
event and every command it deduces (Play, Pause, Stop, EndOfTrack, Seek, SetUri,
...) with the seconds since start. -v also logs the position samples.

run does the same and gives the commands to the followers: the same item (and next
item), Play, Pause, Stop and Seek. The rules are gmrender's relay's: an idle follower
joins (a late one at the master's position), a busy one is left alone, one stopped by
its own control point waits for the master's next item, and one more than 2 s off the
master is sent its position. Stop with Ctrl-C.";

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
            if name == "run" && followers.is_empty() {
                return Err(format!("run needs at least one --follower\n\n{USAGE}"));
            }
            if name == "observe" && !followers.is_empty() {
                return Err(format!("observe takes no --follower; use run\n\n{USAGE}"));
            }
            Command::Relay {
                master: master.ok_or_else(|| format!("{name} needs a master\n\n{USAGE}"))?,
                followers,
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
            poll,
            settings,
        } => relay(master, followers, args.search, poll, settings).await,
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
    search: Duration,
    poll: Duration,
    settings: Settings,
) -> Result<(), master::BoxError> {
    let names: Vec<String> = std::iter::once(master).chain(followers).collect();
    let mut devices = master::find(&names, search).await?;
    let master = devices.remove(0);
    if master::relays_itself(&master) {
        return Err(format!(
            "{} relays itself (gmrender --relay): its followers would get every command twice; \
             use one relay",
            master.friendly_name()
        )
        .into());
    }
    let mut udns = vec![master.udn().to_string()];
    let mut followers = Vec::new();
    for device in &devices {
        if udns.iter().any(|udn| udn == device.udn()) {
            return Err(format!(
                "{} is named twice (as the master or as a follower)",
                device.friendly_name()
            )
            .into());
        }
        udns.push(device.udn().to_string());
        if master::relays_itself(device) {
            // It would pass what it is sent on to its own followers, the master among
            // them maybe.
            tracing::error!(
                follower = device.friendly_name(),
                "relays itself (gmrender --relay): left out"
            );
            continue;
        }
        tracing::info!(follower = device.friendly_name(), "following");
        followers.push(UpnpRenderer::new(device)?);
    }
    if followers.is_empty() && !devices.is_empty() {
        return Err("no follower left".into());
    }
    master::run(master, followers, poll, settings).await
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
