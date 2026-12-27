//! Finds devices on the local network. A tiny packet to every address makes the system ask
//! who has it, and the answers end up in the system's own address table. This needs no root.

use std::io;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::thread;
use std::time::Duration;

use if_addrs::{IfAddr, Ifv4Addr};

use crate::tool::{Answers, Tool};

pub const TOOL: Tool = Tool {
    category: "network",
    name: "hosts",
    about: "Find devices on your network",
    questions: &[],
    run,
};

/// The discard port: a device ignores what arrives there.
const DISCARD: u16 = 9;
const PAUSE: Duration = Duration::from_millis(2);
const WAIT: Duration = Duration::from_secs(1);

fn run(_: &Answers) -> Result<(), String> {
    let (interface, own) = network()
        .map_err(|error| format!("Cannot read the network settings: {error}"))?
        .ok_or("This computer is not on a private network.")?;
    let addresses = addresses(own.ip, own.prefixlen);
    let (Some(first), Some(last)) = (addresses.first(), addresses.last()) else {
        return Err("This network has no room for other devices.".into());
    };

    println!("Looking from {first} to {last} on {interface}");
    knock(&addresses).map_err(|error| format!("Cannot use the network: {error}"))?;
    let table = table().map_err(|error| format!("Cannot read the address table: {error}"))?;
    // A Mac always lists a few addresses of its own, so nothing at all means it is hidden.
    if table.is_empty() && cfg!(target_os = "macos") {
        return Err(super::BLOCKED_ON_MAC.into());
    }
    let mut found: Vec<Device> = table
        .into_iter()
        .filter(|device| device.interface == interface && addresses.contains(&device.address))
        .collect();
    found.sort_by_key(|device| device.address);
    found.dedup_by_key(|device| device.address);

    println!("{:<16} this computer", own.ip);
    for device in &found {
        println!("{:<16} {}", device.address, device.hardware);
    }
    println!("{} other devices", found.len());
    Ok(())
}

/// The private network used to reach the internet, or else the first one.
fn network() -> io::Result<Option<(String, Ifv4Addr)>> {
    let networks: Vec<(String, Ifv4Addr)> = if_addrs::get_if_addrs()?
        .into_iter()
        .filter(|interface| interface.is_oper_up() && !interface.is_p2p())
        .filter_map(|interface| match interface.addr {
            IfAddr::V4(own) if own.ip.is_private() => Some((interface.name, own)),
            _ => None,
        })
        .collect();
    let main = main_address();
    let index = networks
        .iter()
        .position(|(_, own)| Some(IpAddr::V4(own.ip)) == main)
        .unwrap_or(0);
    Ok(networks.into_iter().nth(index))
}

/// The address this computer uses to reach the internet. Nothing is sent: connecting a UDP
/// socket only picks the route, here to an address reserved for documentation.
fn main_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket
        .connect((Ipv4Addr::new(192, 0, 2, 1), DISCARD))
        .ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// Every other address on the network. On a big network, only the 254 around this computer.
fn addresses(own: Ipv4Addr, prefix: u8) -> Vec<Ipv4Addr> {
    let size = 1u32 << (32 - u32::from(prefix.clamp(24, 32)));
    let network = own.to_bits() & !(size - 1);
    (network + 1..network + size - 1)
        .map(Ipv4Addr::from_bits)
        .filter(|address| *address != own)
        .collect()
}

fn knock(addresses: &[Ipv4Addr]) -> io::Result<()> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    // Twice, because a sleeping phone often misses the first one.
    for _ in 0..2 {
        for address in addresses {
            // An error here only means that nobody has this address.
            let _ = socket.send_to(&[0], (*address, DISCARD));
            thread::sleep(PAUSE);
        }
        thread::sleep(WAIT);
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
struct Device {
    address: Ipv4Addr,
    hardware: String,
    interface: String,
}

#[cfg(target_os = "linux")]
fn table() -> io::Result<Vec<Device>> {
    let text = std::fs::read_to_string("/proc/net/arp")?;
    Ok(text.lines().filter_map(linux_line).collect())
}

#[cfg(not(target_os = "linux"))]
fn table() -> io::Result<Vec<Device>> {
    let output = std::process::Command::new("/usr/sbin/arp")
        .arg("-an")
        .output()?;
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text.lines().filter_map(mac_line).collect())
}

/// `192.168.1.1  0x1  0x2  aa:bb:cc:dd:ee:ff  *  eth0`
#[cfg(any(target_os = "linux", test))]
fn linux_line(line: &str) -> Option<Device> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let [address, _, _, hardware, _, interface] = words[..] else {
        return None;
    };
    device(address, hardware, interface)
}

/// `? (192.168.1.1) at a:bb:cc:dd:ee:ff on en0 ifscope [ethernet]`
#[cfg(any(not(target_os = "linux"), test))]
fn mac_line(line: &str) -> Option<Device> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let [_, address, "at", hardware, "on", interface, ..] = words[..] else {
        return None;
    };
    let address = address.strip_prefix('(')?.strip_suffix(')')?;
    device(address, hardware, interface)
}

/// Skips addresses nobody answered for, which have no hardware address.
fn device(address: &str, hardware: &str, interface: &str) -> Option<Device> {
    let parts: Vec<u8> = hardware
        .split(':')
        .map(|part| u8::from_str_radix(part, 16).ok())
        .collect::<Option<_>>()?;
    if parts.len() != 6 || parts.iter().all(|part| *part == 0) {
        return None;
    }
    let parts: Vec<String> = parts.iter().map(|part| format!("{part:02x}")).collect();
    Some(Device {
        address: address.parse().ok()?,
        hardware: parts.join(":"),
        interface: interface.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(address: [u8; 4], hardware: &str, interface: &str) -> Option<Device> {
        Some(Device {
            address: address.into(),
            hardware: hardware.into(),
            interface: interface.into(),
        })
    }

    #[test]
    fn lists_the_other_addresses() {
        let own = Ipv4Addr::new(192, 168, 1, 20);
        let all = addresses(own, 24);
        assert_eq!(all.len(), 253);
        assert_eq!(all[0], Ipv4Addr::new(192, 168, 1, 1));
        assert_eq!(all[252], Ipv4Addr::new(192, 168, 1, 254));
        assert!(!all.contains(&own));

        assert_eq!(addresses(own, 16), all, "a big network is cut to 254");
        assert_eq!(addresses(own, 30).len(), 2);
        assert!(addresses(own, 31).is_empty());
        assert!(addresses(own, 32).is_empty());
    }

    #[test]
    fn reads_the_mac_table() {
        let line = "? (192.168.1.1) at 8:0:27:dd:ee:f on en0 ifscope [ethernet]";
        assert_eq!(
            mac_line(line),
            found([192, 168, 1, 1], "08:00:27:dd:ee:0f", "en0")
        );
        assert_eq!(
            mac_line("? (192.168.1.9) at (incomplete) on en0 ifscope [ethernet]"),
            None
        );
    }

    #[test]
    fn reads_the_linux_table() {
        let line = "172.17.0.2  0x1  0x2  02:42:ac:11:00:02  *  docker0";
        assert_eq!(
            linux_line(line),
            found([172, 17, 0, 2], "02:42:ac:11:00:02", "docker0")
        );
        assert_eq!(
            linux_line("172.17.0.3 0x1 0x0 00:00:00:00:00:00 * docker0"),
            None
        );
        assert_eq!(
            linux_line("IP address  HW type  Flags  HW address  Mask  Device"),
            None
        );
    }
}
