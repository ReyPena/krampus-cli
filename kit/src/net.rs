//! What the network tools share.

use std::net::{IpAddr, ToSocketAddrs};

/// macOS hides the local network from programs until the user allows it. Apple's own Terminal is
/// always allowed; other terminals may not be.
pub const BLOCKED_ON_MAC: &str = "\
macOS may be hiding your local network from this terminal. Allow it in System Settings,
Privacy & Security, Local Network, or run krampus in Apple's Terminal.";

/// Prefers IPv4, which is what most services on a local network listen on.
pub fn resolve(name: &str) -> Result<IpAddr, String> {
    let found: Vec<IpAddr> = (name, 0)
        .to_socket_addrs()
        .map_err(|_| format!("Cannot find {name}. Enter an address or a name, not a link."))?
        .map(|address| address.ip().to_canonical())
        .collect();
    found
        .iter()
        .find(|address| address.is_ipv4())
        .or(found.first())
        .copied()
        .ok_or_else(|| format!("{name} has no address."))
}

/// Whether only this computer or its own network can reach the address.
pub fn is_private(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_private_addresses() {
        let private = |text: &str| is_private(text.parse().unwrap());
        for inside in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.1.1",
            "::1",
            "fd00::1",
            "fe80::1",
        ] {
            assert!(private(inside), "{inside}");
        }
        for outside in [
            "8.8.8.8",
            "172.32.0.1",
            "192.0.2.1",
            "0.0.0.0",
            "2001:db8::1",
        ] {
            assert!(!private(outside), "{outside}");
        }
    }

    #[test]
    fn finds_addresses() {
        assert_eq!(resolve("127.0.0.1"), Ok("127.0.0.1".parse().unwrap()));
        assert_eq!(resolve("::1"), Ok("::1".parse().unwrap()));
        assert!(resolve("localhost").unwrap().is_loopback());
        assert!(resolve("https://example.com/").is_err());
    }
}
