//! `dlna-relay`: list renderers, or observe a master (`docs/dlna-relay.md`).

use std::process::ExitCode;
use std::time::Duration;

use dlna_relay::infer::Settings;
use dlna_relay::master;
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const USAGE: &str = "\
Usage:
  dlna-relay list [--search-secs N]
  dlna-relay observe <renderer> [--poll-ms N] [--seek-threshold-ms N] [--end-margin-ms N]
                                [--search-secs N] [-v]
  dlna-relay --version

<renderer>: a friendly name (case ignored), a UDN or a unique part of it, or the
description URL (http://...).

observe watches the renderer as a relay's master would: it subscribes to its
AVTransport events, polls its position while it plays or pauses (every --poll-ms,
default 1000), and logs every event and every command it deduces (Play, Pause,
Stop, EndOfTrack, Seek, SetUri, ...) with the seconds since start. -v also logs
the position samples. Stop with Ctrl-C.";

struct Args {
    command: Command,
    search: Duration,
    verbose: bool,
}

enum Command {
    List,
    Observe {
        renderer: String,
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
    let mut renderer = None;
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
            "list" | "observe" if command.is_none() => command = Some(arg),
            _ if command.as_deref() == Some("observe") && renderer.is_none() => {
                renderer = Some(arg)
            }
            _ => return Err(format!("unexpected argument {arg:?}\n\n{USAGE}")),
        }
    }
    if poll.is_zero() {
        return Err("--poll-ms must be more than 0".into());
    }
    let command = match command.as_deref() {
        Some("list") => Command::List,
        Some("observe") => Command::Observe {
            renderer: renderer.ok_or_else(|| format!("observe needs a renderer\n\n{USAGE}"))?,
            poll,
            settings,
        },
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
        Command::Observe {
            renderer,
            poll,
            settings,
        } => match master::find(&renderer, args.search).await {
            Ok(device) => master::observe(device, poll, settings).await,
            Err(e) => Err(e),
        },
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

async fn list(search: Duration) -> Result<(), master::BoxError> {
    let devices = master::discover(search).await?;
    if devices.is_empty() {
        println!("no renderer answered within {search:?}");
    }
    for device in devices {
        let avt = if device.find_service(&master::AV_TRANSPORT).is_some() {
            ""
        } else {
            "  (no AVTransport)"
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
