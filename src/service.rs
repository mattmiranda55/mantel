//! The systemd user service that keeps the dashboard running.

use std::path::{Path, PathBuf};
use std::process::Command;

const UNIT: &str = "mantel.service";

fn unit_path(home: &Path) -> PathBuf {
    home.join(".config/systemd/user").join(UNIT)
}

/// At login this starts before the desktop is up, so it has to keep trying without a limit. A night can
/// have turned the monitor off, so it goes on again whenever mantel stops.
fn unit(exe: &Path) -> String {
    format!(
        "\
[Unit]
Description=mantel dashboard
StartLimitIntervalSec=0

[Service]
ExecStart=\"{}\" run
ExecStopPost=-sh -c '[ -z \"$$WAYLAND_DISPLAY\" ] || wlopm --on \"*\" 2>/dev/null'
Restart=always
RestartSec=2

[Install]
WantedBy=default.target
",
        exe.display()
    )
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} {} failed", args.join(" ")))
    }
}

fn systemctl(args: &[&str]) -> Result<(), String> {
    run("systemctl", &[&["--user"], args].concat())
}

fn exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))
}

pub fn start(home: &Path) -> Result<(), String> {
    let path = unit_path(home);
    let folder = path.parent().expect("the unit is in a folder");
    let unit = unit(&exe()?);
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::write(&path, unit))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", "--quiet", UNIT])?;
    restart()
}

pub fn restart() -> Result<(), String> {
    systemctl(&["restart", UNIT])
}

pub fn stop() -> Result<(), String> {
    systemctl(&["stop", UNIT])
}

/// Prints the service's state. `systemctl` also reports a stopped service as a failure.
pub fn status() -> Result<(), String> {
    Command::new("systemctl")
        .args(["--user", "status", "--no-pager", "--lines=5", UNIT])
        .status()
        .map(|_| ())
        .map_err(|e| format!("cannot run systemctl: {e}"))
}

pub fn logs(follow: bool) -> Result<(), String> {
    // `--user -u` finds nothing where the journal is kept in memory, as on Raspberry Pi OS.
    let mut args = vec!["--user-unit", UNIT, "--no-pager", "--lines=100"];
    if follow {
        args.push("--follow");
    }
    run("journalctl", &args)
}

/// Removes the service and this program, and leaves the config.
pub fn uninstall(home: &Path) -> Result<(), String> {
    let path = unit_path(home);
    if path.exists() {
        systemctl(&["disable", "--now", "--quiet", UNIT])?;
        std::fs::remove_file(&path)
            .map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
        systemctl(&["daemon-reload"])?;
    }
    let exe = exe()?;
    std::fs::remove_file(&exe).map_err(|e| format!("cannot remove {}: {e}", exe.display()))
}
