//! Finds devices on the local network. A tiny packet to every address makes the system ask
//! who has it, and the answers end up in the system's own address table. This needs no root.

use std::io;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::process::Command;
use std::thread;
use std::time::Duration;

use if_addrs::{IfAddr, Ifv4Addr};

use krampus_kit::net::BLOCKED_ON_MAC;
use krampus_kit::tool::{Answers, Tool};

pub const TOOL: Tool = Tool {
    category: "network",
    name: "hosts",
    about: "Find devices on your network",
    version: env!("CARGO_PKG_VERSION"),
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
        return Err(BLOCKED_ON_MAC.into());
    }
    let found = on_network(table, &addresses);

    print!("{}", list(own.ip, &found));
    Ok(())
}

fn list(own: Ipv4Addr, found: &[Device]) -> String {
    let mut text = format!("{own:<16} this computer\n");
    for device in found {
        text += &format!("{:<16} {}\n", device.address, device.hardware);
    }
    text + &format!("{} other devices\n", found.len())
}

/// The devices with one of these addresses, in order and without repeats.
fn on_network(mut table: Vec<Device>, addresses: &[Ipv4Addr]) -> Vec<Device> {
    table.retain(|device| addresses.contains(&device.address));
    table.sort_by_key(|device| device.address);
    table.dedup_by_key(|device| device.address);
    table
}

/// The private network to look at, with this computer's address on it.
fn network() -> io::Result<Option<(String, Ifv4Addr)>> {
    let networks = if_addrs::get_if_addrs()?
        .into_iter()
        .filter(|interface| interface.is_oper_up() && !interface.is_p2p())
        .filter_map(|interface| match interface.addr {
            IfAddr::V4(own) if own.ip.is_private() => Some((interface.name, own)),
            _ => None,
        })
        .collect();
    Ok(choose(networks, main_address()))
}

/// The network used to reach the internet, or else the first one.
fn choose(networks: Vec<(String, Ifv4Addr)>, main: Option<IpAddr>) -> Option<(String, Ifv4Addr)> {
    let index = networks
        .iter()
        .position(|(_, own)| Some(IpAddr::V4(own.ip)) == main)
        .unwrap_or(0);
    networks.into_iter().nth(index)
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
}

/// The system's address table: a file on Linux, and the `arp` command everywhere else.
fn table() -> io::Result<Vec<Device>> {
    let text = match std::fs::read_to_string("/proc/net/arp") {
        Ok(text) => text,
        Err(_) => {
            let (program, option) = if cfg!(windows) {
                ("arp", "-a")
            } else {
                ("/usr/sbin/arp", "-an")
            };
            let output = Command::new(program).arg(option).output()?;
            String::from_utf8_lossy(&output.stdout).into_owned()
        }
    };
    Ok(text.lines().filter_map(device).collect())
}

/// Every system writes one device per line, with an IP address and then a hardware address.
/// The words around them differ, and on Windows they are translated, so only these two count.
fn device(line: &str) -> Option<Device> {
    let mut words = line.split_whitespace();
    let address = words.find_map(|word| word.trim_matches(['(', ')']).parse().ok())?;
    let hardware = words.find_map(hardware)?;
    Some(Device { address, hardware })
}

/// Reads `a:bb:cc:dd:ee:ff` or `0a-bb-cc-dd-ee-ff`. All zeros means that nobody answered.
fn hardware(text: &str) -> Option<String> {
    let parts: Vec<u8> = text
        .split([':', '-'])
        .map(|part| u8::from_str_radix(part, 16).ok())
        .collect::<Option<_>>()?;
    if parts.len() != 6 || parts.iter().all(|part| *part == 0) {
        return None;
    }
    let parts: Vec<String> = parts.iter().map(|part| format!("{part:02x}")).collect();
    Some(parts.join(":"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(address: [u8; 4], hardware: &str) -> Option<Device> {
        Some(Device {
            address: address.into(),
            hardware: hardware.into(),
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
        assert_eq!(
            device("? (192.168.1.1) at 8:0:27:dd:ee:f on en0 ifscope [ethernet]"),
            found([192, 168, 1, 1], "08:00:27:dd:ee:0f")
        );
        assert_eq!(
            device("? (192.168.1.9) at (incomplete) on en0 ifscope [ethernet]"),
            None
        );
    }

    #[test]
    fn reads_the_linux_table() {
        assert_eq!(
            device("172.17.0.2  0x1  0x2  02:42:ac:11:00:02  *  docker0"),
            found([172, 17, 0, 2], "02:42:ac:11:00:02")
        );
        assert_eq!(
            device("172.17.0.3  0x1  0x0  00:00:00:00:00:00  *  docker0"),
            None
        );
        assert_eq!(
            device("IP address  HW type  Flags  HW address  Mask  Device"),
            None
        );
    }

    #[test]
    fn reads_the_windows_table_in_any_language() {
        for kind in ["dynamic", "dynamisch", "din\u{fffd}mico"] {
            assert_eq!(
                device(&format!("  192.168.1.1   08-00-27-dd-ee-0f   {kind}")),
                found([192, 168, 1, 1], "08:00:27:dd:ee:0f")
            );
        }
        assert_eq!(device("Interface: 192.168.1.20 --- 0x5"), None);
        assert_eq!(
            device("  Internet Address      Physical Address      Type"),
            None
        );
    }

    #[test]
    fn lists_devices_in_order_without_repeats_or_other_networks() {
        let at = |address| found(address, "08:00:27:dd:ee:0f").unwrap();
        let table = vec![
            at([192, 168, 1, 10]),
            at([192, 168, 1, 2]),
            at([10, 0, 0, 1]),
            at([192, 168, 1, 10]),
            at([192, 168, 1, 255]),
        ];
        let addresses = addresses(Ipv4Addr::new(192, 168, 1, 20), 24);
        assert_eq!(
            on_network(table, &addresses),
            [at([192, 168, 1, 2]), at([192, 168, 1, 10])]
        );
    }

    #[test]
    fn prefers_the_network_that_reaches_the_internet() {
        let network = |name: &str, ip: [u8; 4]| {
            let own = Ifv4Addr {
                ip: ip.into(),
                netmask: Ipv4Addr::new(255, 255, 255, 0),
                prefixlen: 24,
                broadcast: None,
            };
            (name.to_string(), own)
        };
        let chosen = |main: Option<[u8; 4]>| {
            let networks = vec![
                network("docker0", [172, 17, 0, 1]),
                network("en0", [192, 168, 1, 20]),
            ];
            choose(networks, main.map(IpAddr::from)).unwrap().0
        };
        assert_eq!(chosen(Some([192, 168, 1, 20])), "en0");
        assert_eq!(chosen(Some([10, 8, 0, 2])), "docker0", "behind a VPN");
        assert_eq!(chosen(None), "docker0", "offline");
        assert!(choose(vec![], None).is_none());
    }

    #[test]
    fn prints_this_computer_and_then_the_others() {
        let own = Ipv4Addr::new(192, 168, 1, 20);
        let others = [found([192, 168, 1, 1], "08:00:27:dd:ee:0f").unwrap()];
        assert_eq!(
            list(own, &others),
            "192.168.1.20     this computer\n\
             192.168.1.1      08:00:27:dd:ee:0f\n\
             1 other devices\n"
        );
        assert_eq!(
            list(own, &[]),
            "192.168.1.20     this computer\n0 other devices\n"
        );
    }

    #[test]
    fn reads_the_settings_of_this_computer() {
        network().unwrap();
        table().unwrap();
    }
}
