//! Finds open TCP ports by connecting to them.

use std::collections::BTreeSet;
use std::io::{self, ErrorKind};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use krampus_kit::ask;
use krampus_kit::net::{BLOCKED_ON_MAC, is_private, resolve};
use krampus_kit::tool::{Answers, Question, Tool};

pub const TOOL: Tool = Tool {
    category: "network",
    name: "ports",
    about: "Find open ports on a machine",
    version: env!("CARGO_PKG_VERSION"),
    questions: &[
        Question::required("address", "Which address or name?"),
        Question::optional(
            "ports",
            "Which ports? (like 22,80,8000-8100, empty for common ones)",
        ),
    ],
    run,
};

/// Windows tries a closed port again for about two seconds before it says so.
const TIMEOUT: Duration = Duration::from_secs(if cfg!(windows) { 3 } else { 1 });
/// Below the 256 files a program may have open on a Mac.
const AT_ONCE: usize = 100;

const COMMON: &[(u16, &str)] = &[
    (21, "ftp"),
    (22, "ssh"),
    (23, "telnet"),
    (25, "smtp"),
    (53, "dns"),
    (80, "http"),
    (110, "pop3"),
    (111, "rpcbind"),
    (135, "msrpc"),
    (139, "netbios"),
    (143, "imap"),
    (389, "ldap"),
    (443, "https"),
    (445, "smb"),
    (465, "smtps"),
    (548, "afp"),
    (587, "smtp submission"),
    (631, "printing"),
    (636, "ldaps"),
    (993, "imaps"),
    (995, "pop3s"),
    (1433, "sql server"),
    (1521, "oracle"),
    (1883, "mqtt"),
    (2049, "nfs"),
    (2375, "docker"),
    (3000, "web development"),
    (3306, "mysql"),
    (3389, "remote desktop"),
    (5000, "web development, airplay"),
    (5432, "postgresql"),
    (5900, "vnc"),
    (6379, "redis"),
    (8000, "http"),
    (8080, "http"),
    (8443, "https"),
    (9100, "printing"),
    (9200, "elasticsearch"),
    (11211, "memcached"),
    (27017, "mongodb"),
];

fn run(answers: &Answers) -> Result<(), String> {
    let name = answers.get("address").ok_or("Enter an address.")?;
    let ports = match answers.get("ports") {
        Some(text) => parse_ports(text)?,
        None => COMMON.iter().map(|(port, _)| *port).collect(),
    };
    let address = resolve(name)?;
    let shown = if name == address.to_string() {
        name.to_string()
    } else {
        format!("{name} ({address})")
    };
    if !is_private(address) {
        ask::permission(&shown)?;
    }

    println!("Testing {} ports on {shown}", ports.len());
    let result = scan(address, &ports);
    if let (0, 0, Some(error)) = (result.open.len(), result.closed, &result.error) {
        let mut problem = format!("Cannot reach {shown}: {error}");
        if cfg!(target_os = "macos") && error.kind() == ErrorKind::HostUnreachable {
            problem = format!("{problem}\n{}", BLOCKED_ON_MAC);
        }
        return Err(problem);
    }
    for port in &result.open {
        println!("{port:<6} {}", service(*port));
    }
    println!(
        "{} open, {} closed, {} did not answer",
        result.open.len(),
        result.closed,
        ports.len() - result.open.len() - result.closed
    );
    Ok(())
}

/// Reads `22,80,8000-8100`, sorted and without repeats.
fn parse_ports(text: &str) -> Result<Vec<u16>, String> {
    let port = |text: &str| {
        text.trim()
            .parse::<u16>()
            .ok()
            .filter(|port| *port > 0)
            .ok_or_else(|| format!("\"{}\" is not a port from 1 to 65535.", text.trim()))
    };
    let mut ports = BTreeSet::new();
    for part in text.split(',') {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        let (first, last) = (port(first)?, port(last)?);
        if first > last {
            return Err(format!("Write the range as {last}-{first}."));
        }
        ports.extend(first..=last);
    }
    Ok(ports.into_iter().collect())
}

#[derive(Default)]
struct Scan {
    open: Vec<u16>,
    closed: usize,
    /// Something other than "closed" or "no answer", such as having no network.
    error: Option<io::Error>,
}

fn scan(address: IpAddr, ports: &[u16]) -> Scan {
    let next = AtomicUsize::new(0);
    let result = Mutex::new(Scan::default());
    thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(ports.len()) {
            scope.spawn(|| {
                while let Some(&port) = ports.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let tried =
                        TcpStream::connect_timeout(&SocketAddr::new(address, port), TIMEOUT)
                            .map(drop);
                    let mut result = result.lock().unwrap();
                    match tried {
                        Ok(()) => result.open.push(port),
                        Err(error) => match error.kind() {
                            ErrorKind::ConnectionRefused => result.closed += 1,
                            ErrorKind::TimedOut => {}
                            _ => result.error = Some(error),
                        },
                    }
                }
            });
        }
    });
    let mut result = result.into_inner().unwrap();
    result.open.sort_unstable();
    result
}

fn service(port: u16) -> &'static str {
    COMMON
        .iter()
        .find(|(known, _)| *known == port)
        .map_or("unknown", |(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn reads_ports() {
        assert_eq!(parse_ports("80"), Ok(vec![80]));
        assert_eq!(parse_ports("443, 20-22,21"), Ok(vec![20, 21, 22, 443]));
        assert_eq!(parse_ports("1-65535").unwrap().len(), 65535);
        for wrong in ["", "0", "65536", "http", "80,", "9-", "20-10", "-5"] {
            assert!(parse_ports(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn tells_open_from_closed_on_this_computer() {
        let listen = || TcpListener::bind("127.0.0.1:0").unwrap();
        let port = |listener: &TcpListener| listener.local_addr().unwrap().port();
        let listener = listen();
        let open = port(&listener);
        // This listener is gone at the end of the line, which closes its port.
        let closed = port(&listen());

        let result = scan("127.0.0.1".parse().unwrap(), &[closed, open]);
        assert_eq!(result.open, [open]);
        assert_eq!(result.closed, 1);
        assert!(result.error.is_none());
    }

    #[test]
    fn common_ports_are_sorted_without_repeats() {
        assert!(COMMON.is_sorted_by(|a, b| a.0 < b.0));
        assert!(COMMON.len() <= AT_ONCE);
    }

    #[test]
    fn names_services() {
        assert_eq!(service(22), "ssh");
        assert_eq!(service(1), "unknown");
    }
}
