//! The commands.

use crate::control::{self, Message, Order};
use crate::mistakes::closest;
use crate::modules::duration;
use crate::{config, dashboard, layouts, power, service, update};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

pub const HELP: &str = "\
An always-on dashboard.

Usage: mantel <command>

  init [LAYOUT]   write a config to ~/.config/mantel.toml: a clock and the date,
                  or one of the layouts below
  start           run the dashboard now and at every login
  stop            stop it until the next login
  reload          check the config, then restart the dashboard
  status          show whether it is running
  logs [-f]       show its messages, and with -f keep showing new ones
  check           look for mistakes in the config
  page            name the pages, with a mark at the one on screen
  page NAME       turn to a page, or to the next or previous one
  screen on|off   turn the monitor on or off until the night next starts or ends
  screen auto     go by the night again
  say TEXT        show a text on the screen for 30 seconds, or --for 5m
  say --clear     take it off the screen
  ask QUESTION    have the assistant answer it on the screen
  listen          have the assistant listen to its microphone, or stop
  config export   print the config without links, keys and other private things
  update          install the newest release, and restart the dashboard if it is on
  uninstall       remove the service and this program, and keep the config

  run             open the dashboard from this terminal

Layouts:
  family          weather, events and games over a large clock, and headlines
  desk            a smaller clock with weather and headlines, for a side monitor
  agenda          a long list of events beside the time and the weather
  photos          your own pictures on the whole screen, with the time and date
  pages           the family layout by day, and photos in the evening
  kitchen         the days ahead, a to-do list, and the weather hour by hour
  hallway         for a monitor turned on its side: clock, weather and events
  night           a dim clock and nothing else, for a bedroom

Options:
  --config FILE   use this config, for check, config export and run
  --windowed      open in a window, for run

The dashboard rereads its config whenever you save it. Esc or q closes it.";

/// The first word of each.
const COMMANDS: [&str; 18] = [
    "init",
    "start",
    "stop",
    "reload",
    "status",
    "logs",
    "check",
    "page",
    "screen",
    "say",
    "ask",
    "listen",
    "config",
    "update",
    "uninstall",
    "run",
    "help",
    "version",
];

#[derive(Debug, PartialEq)]
enum Command {
    Help,
    Version,
    Init {
        layout: Option<String>,
    },
    Start,
    Stop,
    Reload,
    Status,
    Logs {
        follow: bool,
    },
    Check {
        config: Option<PathBuf>,
    },
    Export {
        config: Option<PathBuf>,
    },
    /// For the mantel that is running.
    Order(Order),
    Update,
    Uninstall,
    Run {
        config: Option<PathBuf>,
        windowed: bool,
    },
}

/// Everything after `mantel say`, which can also be in quotes.
fn say(args: &[String]) -> Result<Order, String> {
    let (mut words, mut seconds, mut clear) = (Vec::new(), None, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--clear" => clear = true,
            "--for" => {
                let time = args.next().ok_or("--for needs a time, like \"5m\"")?;
                seconds = Some(duration("--for", time)?.as_secs());
            }
            option if option.starts_with("--") && !option.contains(' ') => {
                return Err(format!("say has no option {option}"));
            }
            word => words.push(word),
        }
    }
    match (clear, seconds) {
        (false, seconds) => Message::new(&words.join(" "), seconds.unwrap_or(30)).map(Order::Say),
        (true, None) if words.is_empty() => Ok(Order::Clear),
        (true, _) => Err("--clear goes alone".into()),
    }
}

fn parse(args: &[String]) -> Result<Command, String> {
    if args.first().is_some_and(|command| command == "say") {
        return say(&args[1..]).map(Command::Order);
    }
    if args.first().is_some_and(|command| command == "ask") {
        return Order::ask(&args[1..].join(" ")).map(Command::Order);
    }
    let mut words = Vec::new();
    let (mut config, mut windowed, mut follow) = (None, false, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => config = Some(args.next().ok_or("--config needs a file")?.into()),
            "--windowed" => windowed = true,
            "-f" | "--follow" => follow = true,
            word => words.push(word),
        }
    }
    let (command, used) = match words[..] {
        [] | ["help" | "--help" | "-h"] => (Command::Help, [false; 3]),
        ["version" | "--version" | "-V"] => (Command::Version, [false; 3]),
        ["init"] => (Command::Init { layout: None }, [false; 3]),
        ["init", layout] => {
            let layout = Some(layout.into());
            (Command::Init { layout }, [false; 3])
        }
        ["start"] => (Command::Start, [false; 3]),
        ["stop"] => (Command::Stop, [false; 3]),
        ["reload"] => (Command::Reload, [false; 3]),
        ["status"] => (Command::Status, [false; 3]),
        ["page" | "screen", ..] => (Command::Order(Order::parse(&words.join(" "))?), [false; 3]),
        ["listen"] => (Command::Order(Order::Listen), [false; 3]),
        ["update"] => (Command::Update, [false; 3]),
        ["uninstall"] => (Command::Uninstall, [false; 3]),
        ["logs"] => (Command::Logs { follow }, [false, false, true]),
        ["check"] => {
            let config = config.clone();
            (Command::Check { config }, [true, false, false])
        }
        ["config", "export"] => {
            let config = config.clone();
            (Command::Export { config }, [true, false, false])
        }
        ["run"] => {
            let config = config.clone();
            (Command::Run { config, windowed }, [true, true, false])
        }
        [word, ..] => {
            let whole = words.join(" ");
            let meant = closest(word, &COMMANDS).filter(|meant| *meant != word);
            let hint = meant.map(|meant| format!(". Did you mean {meant:?}?"));
            let help = ". `mantel help` lists the commands";
            let hint = hint.as_deref().unwrap_or(help);
            return Err(format!("there is no command {whole:?}{hint}"));
        }
    };
    let given = [
        ("--config", config.is_some()),
        ("--windowed", windowed),
        ("-f", follow),
    ];
    for ((option, given), used) in given.into_iter().zip(used) {
        if given && !used {
            return Err(format!("{option} does nothing here"));
        }
    }
    Ok(command)
}

fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("HOME is not set".into())
}

fn default_config() -> Result<PathBuf, String> {
    Ok(home()?.join(".config/mantel.toml"))
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| match e.kind() {
        ErrorKind::NotFound => format!(
            "there is no config at {}. Run `mantel init` to make one",
            path.display()
        ),
        _ => format!("cannot read {}: {e}", path.display()),
    })
}

fn check(path: &Path) -> Result<(), String> {
    let config = config::check(&read(path)?, path)
        .map_err(|e| format!("{} has mistakes:\n{e}", path.display()))?;
    for warning in config::warnings(&config) {
        eprintln!("mantel: {warning}");
    }
    if config.turns_off()
        && cfg!(target_os = "linux")
        && let Err(e) = power::check(power::PROGRAM)
    {
        eprintln!("mantel: [night] {e}");
    }
    Ok(())
}

fn init(path: &Path, text: &str) -> Result<(), String> {
    let cannot = |e: std::io::Error| match e.kind() {
        ErrorKind::AlreadyExists => format!(
            "{} is already there. Rename it first if you want a new one",
            path.display()
        ),
        _ => format!("cannot write {}: {e}", path.display()),
    };
    std::fs::create_dir_all(path.parent().expect("the config is in a folder")).map_err(cannot)?;
    let mut options = std::fs::File::options();
    options.write(true).create_new(true);
    // It can hold keys and private links.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path).map_err(cannot)?;
    file.write_all(text.as_bytes()).map_err(cannot)
}

pub fn main(args: &[String]) -> Result<(), String> {
    let command = parse(args)?;
    let or_default = |path: Option<PathBuf>| path.map_or_else(default_config, Ok);
    match command {
        Command::Help => println!("{HELP}"),
        Command::Version => println!("mantel {}", env!("CARGO_PKG_VERSION")),
        Command::Init { layout } => {
            let text = layout.map_or(Ok(config::STARTER), |name| layouts::find(&name))?;
            let path = default_config()?;
            init(&path, text)?;
            println!("Wrote {}. Run `mantel start` to show it.", path.display());
            let (list, items) = layouts::TODO;
            let file = home()?.join(list.trim_start_matches("~/"));
            if text.contains(list) && !file.exists() {
                std::fs::write(&file, items)
                    .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
                println!("Wrote {}, the list that it shows.", file.display());
            }
        }
        Command::Start => {
            check(&default_config()?)?;
            service::start(&home()?)?;
            println!("Started. It will also start at login.");
        }
        Command::Stop => {
            service::stop()?;
            println!("Stopped until the next login.");
        }
        Command::Reload => {
            check(&default_config()?)?;
            service::restart()?;
            println!("Restarted.");
        }
        Command::Status => service::status()?,
        Command::Logs { follow } => service::logs(follow)?,
        Command::Check { config } => {
            let path = or_default(config)?;
            check(&path)?;
            println!("{} has no mistakes.", path.display());
        }
        Command::Export { config } => print!("{}", config::export(&read(&or_default(config)?)?)?),
        Command::Order(order) => {
            for line in control::send(&order)? {
                println!("{line}");
            }
        }
        Command::Update => update::run(&home()?)?,
        Command::Uninstall => {
            service::uninstall(&home()?)?;
            println!(
                "Removed. Your config is still at {}.",
                default_config()?.display()
            );
        }
        Command::Run { config, windowed } => {
            needs_desktop()?;
            dashboard::run(or_default(config)?, !windowed);
        }
    }
    Ok(())
}

fn needs_desktop() -> Result<(), String> {
    let set = |name| std::env::var_os(name).is_some();
    if cfg!(target_os = "linux") && !set("WAYLAND_DISPLAY") && !set("DISPLAY") {
        return Err("no desktop is running: WAYLAND_DISPLAY and DISPLAY are not set".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(line: &str) -> Result<Command, String> {
        parse(
            &line
                .split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn commands_parse() {
        assert_eq!(command(""), Ok(Command::Help));
        assert_eq!(command("logs -f"), Ok(Command::Logs { follow: true }));
        let config = Some("a.toml".into());
        assert_eq!(
            command("config export --config a.toml"),
            Ok(Command::Export { config })
        );
        assert_eq!(command("page"), Ok(Command::Order(Order::Pages)));
        let say = |text: &str, seconds| {
            let message = Message::new(text, seconds).unwrap();
            Ok(Command::Order(Order::Say(message)))
        };
        assert_eq!(command("say Dinner is ready"), say("Dinner is ready", 30));
        assert_eq!(command("say --for 5m Dinner -f"), say("Dinner -f", 300));
        assert_eq!(command("say --clear"), Ok(Command::Order(Order::Clear)));
        let question = Order::Ask("How far is --config -f?".into());
        assert_eq!(
            command("ask How far is --config -f?"),
            Ok(Command::Order(question))
        );
        assert_eq!(command("listen"), Ok(Command::Order(Order::Listen)));
        assert!(command("ask").unwrap_err().contains("no question"));
        assert_eq!(command("init"), Ok(Command::Init { layout: None }));
        let layout = Some("desk".into());
        assert_eq!(command("init desk"), Ok(Command::Init { layout }));
        let config = Some("a.toml".into());
        let run = Command::Run {
            config,
            windowed: true,
        };
        assert_eq!(command("run --windowed --config a.toml"), Ok(run));
        for bad in [
            "nope",
            "config",
            "start now",
            "update now",
            "init family desk",
            "check --config",
            "start --windowed",
            "--nope",
            "page a b",
            "say",
            "say Hi --for",
            "say Hi --for soon",
            "say Hi --for 0.5s",
            "say Hi --claer",
            "say Hi --clear",
        ] {
            assert!(command(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn mistyped_commands_get_a_hint() {
        let error = |line: &str| command(line).unwrap_err();
        assert_eq!(
            error("strat"),
            "there is no command \"strat\". Did you mean \"start\"?"
        );
        assert!(error("uninstal now").ends_with("mean \"uninstall\"?"));
        assert!(error("start now").ends_with("lists the commands"));
        assert!(error("--nope").ends_with("lists the commands"));
        for name in COMMANDS {
            assert!(
                name == "help" || name == "version" || HELP.contains(&format!("\n  {name} ")),
                "{name}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn init_never_overwrites_and_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("mantel-init-{}", std::process::id()));
        let path = folder.join("mantel.toml");
        init(&path, config::STARTER).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        std::fs::write(&path, "mine").unwrap();
        assert!(init(&path, "new").unwrap_err().contains("already there"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
