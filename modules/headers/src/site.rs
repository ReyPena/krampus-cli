//! Reads the address and gets the headers of its page.

use std::io::ErrorKind;
use std::time::Duration;

use krampus_kit::net::{BLOCKED_ON_MAC, is_private, resolve};
use ureq::http::{HeaderMap, Uri, header::LOCATION};
use ureq::{Agent, Error};

use crate::clean;

const MOST_REDIRECTS: usize = 5;

#[derive(Debug)]
pub struct Page {
    pub address: String,
    pub https: bool,
    pub status: u16,
    pub headers: HeaderMap,
}

/// Reads `example.com` or a whole link. Without a scheme it is https.
pub fn read_address(text: &str) -> Result<Uri, String> {
    let link = if text.contains("://") {
        text.to_string()
    } else {
        format!("https://{text}")
    };
    link.parse::<Uri>()
        .ok()
        .filter(|uri| matches!(uri.scheme_str(), Some("http" | "https")))
        .filter(|uri| !host(uri).is_empty())
        .filter(is_plain)
        .ok_or_else(|| {
            format!(
                "\"{}\" is not a site. Enter one like example.com or https://example.com/page.",
                clean(text, 60)
            )
        })
}

/// Whether there is only a host and maybe a port. A name and password would be sent to the site.
fn is_plain(uri: &Uri) -> bool {
    let plain = match uri.port_u16() {
        Some(port) => format!("{}:{port}", host(uri)),
        None => host(uri).to_string(),
    };
    uri.authority().is_some_and(|full| full.as_str() == plain)
}

/// Gets one page without its body, and follows redirects that stay on the same site.
///
/// `permission` is asked once, before anything is sent to a host that is not on a private network.
pub fn get(start: Uri, permission: impl Fn(&str) -> Result<(), String>) -> Result<Page, String> {
    let agent: Agent = Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent("krampus")
        .http_status_as_error(false)
        // Redirects are followed here, to see where they lead first.
        .max_redirects(0)
        .build()
        .into();
    let mut address = start;
    let mut allowed = false;
    for _ in 0..=MOST_REDIRECTS {
        let name = clean(host(&address), 60);
        // Checked again after a redirect: www may be public when the plain name is not.
        if !allowed && !is_private(find(&address)?) {
            permission(&name)?;
            allowed = true;
        }
        let response = agent
            .get(&address)
            .call()
            .map_err(|error| cannot_reach(&address, &error))?;
        let status = response.status().as_u16();
        let headers = response.headers();
        let leads_to = headers
            .get(LOCATION)
            .filter(|_| matches!(status, 301 | 302 | 303 | 307 | 308));
        let Some(location) = leads_to else {
            return Ok(Page {
                https: address.scheme_str() == Some("https"),
                address: address.to_string(),
                status,
                headers: headers.clone(),
            });
        };
        let next = follow(&address, &String::from_utf8_lossy(location.as_bytes()))?;
        if !same_site(host(&address), host(&next)) {
            return Err(format!(
                "{name} leads to another site, {}. Nothing was sent there.\n\
                 To check that one, run this again with {}",
                clean(host(&next), 60),
                clean(&origin(&next), 80)
            ));
        }
        address = next;
    }
    Err(format!(
        "{} redirects more than {MOST_REDIRECTS} times. Try the address of a page on it.",
        clean(host(&address), 60)
    ))
}

fn find(address: &Uri) -> Result<std::net::IpAddr, String> {
    let name = host(address);
    resolve(name.trim_matches(['[', ']'])).map_err(|_| {
        format!(
            "Cannot find {}. Check the name and your connection.",
            clean(name, 60)
        )
    })
}

fn cannot_reach(address: &Uri, error: &Error) -> String {
    let mut problem = format!(
        "Cannot read {}: {}",
        clean(&origin(address), 80),
        clean(&error.to_string(), 200)
    );
    if address.scheme_str() == Some("https") {
        problem += "\nIf the site has no https, start the address with http://";
    }
    if cfg!(target_os = "macos")
        && matches!(error, Error::Io(error) if error.kind() == ErrorKind::HostUnreachable)
    {
        problem = format!("{problem}\n{BLOCKED_ON_MAC}");
    }
    problem
}

/// Where a redirect leads. It may be a whole link or only a part of one.
fn follow(from: &Uri, location: &str) -> Result<Uri, String> {
    let location = location.split('#').next().unwrap_or_default().trim();
    let path = from.path();
    let whole_link = location
        .split_once("://")
        .is_some_and(|(scheme, _)| !scheme.contains(['/', '?']));
    let link = if whole_link {
        location.to_string()
    } else if location.starts_with("//") {
        format!("{}:{location}", from.scheme_str().unwrap_or("https"))
    } else if location.starts_with('/') {
        format!("{}{location}", origin(from))
    } else if location.starts_with('?') {
        format!("{}{path}{location}", origin(from))
    } else {
        let folder = path.rfind('/').map_or("/", |end| &path[..=end]);
        format!("{}{folder}{location}", origin(from))
    };
    read_address(&link).map_err(|_| {
        format!(
            "{} redirects to \"{}\", which is not a link.",
            clean(host(from), 60),
            clean(location, 60)
        )
    })
}

/// The same name, with or without www.
fn same_site(a: &str, b: &str) -> bool {
    let plain = |host: &str| {
        let host = host.to_lowercase();
        let host = host.trim_end_matches('.');
        host.strip_prefix("www.").unwrap_or(host).to_string()
    };
    plain(a) == plain(b)
}

fn host(uri: &Uri) -> &str {
    uri.host().unwrap_or_default()
}

/// The link without its path.
fn origin(uri: &Uri) -> String {
    let authority = uri.authority().map_or("", |authority| authority.as_str());
    format!("{}://{authority}", uri.scheme_str().unwrap_or("https"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uri(text: &str) -> Uri {
        text.parse().unwrap()
    }

    #[test]
    fn reads_addresses() {
        for (text, expected) in [
            ("example.com", "https://example.com/"),
            ("example.com/a?b=c", "https://example.com/a?b=c"),
            ("example.com:8443", "https://example.com:8443/"),
            ("https://example.com/path", "https://example.com/path"),
            ("http://127.0.0.1:80/", "http://127.0.0.1:80/"),
            ("HTTP://example.com", "http://example.com/"),
            ("http://[::1]:80/", "http://[::1]:80/"),
        ] {
            assert_eq!(read_address(text).unwrap().to_string(), expected, "{text}");
        }
    }

    #[test]
    fn refuses_what_is_not_a_site() {
        for wrong in [
            "",
            "https://",
            "http://:80",
            "ftp://example.com",
            "two words",
            "me:secret@example.com",
            "example.com:port",
            "example.com:99999",
        ] {
            assert!(read_address(wrong).is_err(), "{wrong}");
        }
        assert!(!read_address("a \x1b[31m").unwrap_err().contains('\x1b'));
    }

    #[test]
    fn follows_whole_and_partial_links() {
        let from = uri("https://example.com:8443/a/b?c");
        for (location, expected) in [
            ("http://other.com/x#y", "http://other.com/x"),
            ("//other.com/x", "https://other.com/x"),
            ("/x", "https://example.com:8443/x"),
            (
                "/x?to=http://other.com",
                "https://example.com:8443/x?to=http://other.com",
            ),
            ("x", "https://example.com:8443/a/x"),
            ("?x", "https://example.com:8443/a/b?x"),
        ] {
            assert_eq!(
                follow(&from, location).unwrap(),
                uri(expected),
                "{location}"
            );
        }
        for wrong in ["ftp://example.com/", "https://", "https://me@example.com/"] {
            assert!(follow(&from, wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn only_www_is_the_same_site() {
        assert!(same_site("example.com", "www.example.com"));
        assert!(same_site("www.Example.com", "example.com."));
        assert!(!same_site("example.com", "login.example.com"));
        assert!(!same_site("example.com", "example.com.evil.test"));
        assert!(!same_site("example.com", "wwwexample.com"));
    }

    #[test]
    fn sends_nothing_without_permission() {
        // An address kept for documentation. The refusal comes before any connection.
        let refuse = |host: &str| Err(format!("asked for {host}"));
        let result = get(uri("http://192.0.2.1/"), refuse);
        assert_eq!(result.unwrap_err(), "asked for 192.0.2.1");
    }
}
