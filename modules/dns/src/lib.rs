//! Looks up the DNS records of a domain, and whether its mail is protected against fakes.

mod lookup;
mod mail;
mod show;

use std::net::{IpAddr, SocketAddr};

use hickory_resolver::proto::rr::Name;
use krampus_kit::tool::{Answers, Question, Tool};

pub const TOOL: Tool = Tool {
    category: "network",
    name: "dns",
    about: "Look up the DNS records of a domain",
    version: env!("CARGO_PKG_VERSION"),
    questions: &[
        Question::required("domain", "Which domain?"),
        Question::optional(
            "server",
            "Which DNS server? (an IP address, empty for this computer's own)",
        ),
    ],
    run,
};

fn run(answers: &Answers) -> Result<(), String> {
    let domain = parse_domain(answers.get("domain").ok_or("Enter a domain.")?)?;
    let server = answers.get("server").map(parse_server).transpose()?;
    let found = lookup::look_up(&domain, server)?;
    let from = match server {
        Some(server) => server.to_string(),
        None => "this computer's own DNS server".into(),
    };
    println!("{}", show::report(&domain, &from, &found)?);
    Ok(())
}

/// Reads a domain, and returns it the way DNS writes it: `bücher.de` is `xn--bcher-kva.de`.
fn parse_domain(text: &str) -> Result<String, String> {
    if text.contains([':', '/', '@']) {
        return Err(match name_inside(text) {
            Some(name) => format!("Enter only the domain, without the rest: {name}"),
            None => "Enter a domain like example.com, not a link or an address.".into(),
        });
    }
    if text.parse::<IpAddr>().is_ok() {
        return Err("That is an IP address. Enter a domain like example.com.".into());
    }
    let allowed = |c: char| !c.is_ascii() || c.is_ascii_alphanumeric() || "-_.".contains(c);
    let name = text.strip_suffix('.').unwrap_or(text);
    Some(name)
        .filter(|name| !name.is_empty() && name.chars().all(allowed))
        .and_then(|name| Name::from_str_relaxed(name).ok())
        .map(|name| name.to_ascii())
        .ok_or_else(|| "That is not a domain. Enter one like example.com.".into())
}

/// The domain in a link like `https://example.com/page` or a mail address.
fn name_inside(text: &str) -> Option<String> {
    let rest = text.split_once("://").map_or(text, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?;
    let host = host.split(':').next()?;
    parse_domain(host).ok()
}

/// Reads `9.9.9.9`, or `127.0.0.1:5353` for a server on an unusual port.
fn parse_server(text: &str) -> Result<SocketAddr, String> {
    text.parse::<IpAddr>()
        .map(|ip| SocketAddr::new(ip, 53))
        .or_else(|_| text.parse())
        .ok()
        .filter(|server| server.port() > 0)
        .ok_or_else(|| {
            "The server has to be an IP address like 9.9.9.9. Leave it empty to use this \
             computer's own."
                .into()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_domains() {
        for (text, expected) in [
            ("example.com", "example.com"),
            ("example.com.", "example.com"),
            ("_dmarc.example.com", "_dmarc.example.com"),
            ("bücher.de", "xn--bcher-kva.de"),
            ("com", "com"),
        ] {
            assert_eq!(parse_domain(text).as_deref(), Ok(expected), "{text}");
        }
        let long = format!("{}.com", "a".repeat(64));
        for wrong in [
            "",
            ".",
            "a..b",
            "a b.com",
            "a\\b.com",
            "a\x1b.com",
            "1.2.3.4",
            "::1",
            &long,
        ] {
            assert!(parse_domain(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn helps_with_links() {
        for link in [
            "https://example.com/a?b=c",
            "http://user@example.com:8080/",
            "example.com/page",
            "example.com:443",
            "someone@example.com",
        ] {
            let problem = parse_domain(link).unwrap_err();
            assert!(problem.ends_with(": example.com"), "{link}: {problem}");
        }
        let problem = parse_domain("https://\x1b[31m/").unwrap_err();
        assert!(!problem.contains('\x1b'));
    }

    #[test]
    fn reads_servers() {
        for (text, expected) in [
            ("9.9.9.9", "9.9.9.9:53"),
            ("127.0.0.1:5353", "127.0.0.1:5353"),
            ("::1", "[::1]:53"),
            ("[::1]:5353", "[::1]:5353"),
        ] {
            assert_eq!(parse_server(text), Ok(expected.parse().unwrap()), "{text}");
        }
        for wrong in ["dns.example", "9.9.9", "9.9.9.9:0", "https://9.9.9.9"] {
            assert!(parse_server(wrong).is_err(), "{wrong}");
        }
    }
}
