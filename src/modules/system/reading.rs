//! Reads the state of this machine. What it doesn't have gives `None`.

use crate::stats;
use serde::Deserialize;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Temperature,
    /// How much is in use.
    Memory,
    /// How much is free where the system is.
    Disk,
    Uptime,
    /// The one on the home network.
    Address,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Celsius(f64),
    Percent(u64),
    /// In bytes.
    Free(u64),
    Minutes(i64),
    Address(IpAddr),
}

pub fn read(part: Part) -> Option<Value> {
    let file = |path: &str| std::fs::read_to_string(path).ok();
    match part {
        Part::Temperature => stats::temperature().map(Value::Celsius),
        Part::Memory => used(&file("/proc/meminfo")?).map(Value::Percent),
        Part::Disk => disk().map(Value::Free),
        Part::Uptime => minutes(&file("/proc/uptime")?).map(Value::Minutes),
        Part::Address => address().map(Value::Address),
    }
}

fn used(meminfo: &str) -> Option<u64> {
    let kilobytes = |name: &str| -> Option<u64> {
        let rest = meminfo.lines().find_map(|line| line.strip_prefix(name))?;
        rest.split_whitespace().next()?.parse().ok()
    };
    let (total, free) = (kilobytes("MemTotal:")?, kilobytes("MemAvailable:")?);
    (total.saturating_sub(free) * 100).checked_div(total)
}

fn minutes(uptime: &str) -> Option<i64> {
    let seconds: f64 = uptime.split_whitespace().next()?.parse().ok()?;
    Some((seconds / 60.0) as i64)
}

fn disk() -> Option<u64> {
    let output = Command::new("df")
        .args(["-kP", "/"])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    free(&String::from_utf8_lossy(&output.stdout))
}

fn free(df: &str) -> Option<u64> {
    let kilobytes: u64 = df.lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()?;
    Some(kilobytes * 1_024)
}

/// The address that this machine would reach the internet from. This sends nothing.
fn address() -> Option<IpAddr> {
    let from = |own: IpAddr, other: IpAddr| {
        let socket = UdpSocket::bind((own, 0)).ok()?;
        socket.connect((other, 9)).ok()?;
        Some(socket.local_addr().ok()?.ip())
    };
    // Both are reserved for examples.
    let (four, six) = ([192, 0, 2, 1], [0x2001, 0xdb8, 0, 0, 0, 0, 0, 1]);
    from(Ipv4Addr::UNSPECIFIED.into(), four.into())
        .or_else(|| from(Ipv6Addr::UNSPECIFIED.into(), six.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_files_parse() {
        let meminfo = "MemTotal:        3884304 kB\nMemFree:          150000 kB\nMemAvailable:    2913228 kB\n";
        assert_eq!(used(meminfo), Some(25));
        assert_eq!(used("MemTotal: 0 kB\nMemAvailable: 0 kB"), None);
        assert_eq!(used("MemTotal: 5 kB"), None);
        assert_eq!(minutes("12345.67 45678.90\n"), Some(205));
        assert_eq!(minutes(""), None);
        let df = "Filesystem     1024-blocks    Used Available Capacity Mounted on\n/dev/mmcblk0p2    30000000 9000000  20000000      31% /\n";
        assert_eq!(free(df), Some(20_480_000_000));
        assert_eq!(free("df: nothing"), None);
    }
}
