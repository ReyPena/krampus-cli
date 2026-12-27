//! Asks the DNS server.

use std::net::SocketAddr;
use std::time::Duration;

use hickory_resolver::TokioResolver;
use hickory_resolver::config::{NameServerConfig, ResolveHosts, ResolverConfig};
use hickory_resolver::lookup::Lookup;
use hickory_resolver::net::runtime::TokioRuntimeProvider;
use hickory_resolver::net::{DnsError, NetError};
use hickory_resolver::proto::op::ResponseCode;
use hickory_resolver::proto::rr::{RData, RecordType};

use crate::show::{plain, value};

/// What is asked about the domain, in the order it is shown.
const TYPES: [RecordType; 8] = [
    RecordType::A,
    RecordType::AAAA,
    RecordType::CNAME,
    RecordType::MX,
    RecordType::NS,
    RecordType::TXT,
    RecordType::SOA,
    RecordType::CAA,
];
/// For one try. A lost question is sent again before this is over.
const TRY: Duration = Duration::from_secs(3);
/// For everything, since all questions are asked at the same time.
const TOTAL: Duration = Duration::from_secs(6);

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// Empty when the name exists without records of this type.
    Records(Vec<String>),
    NoSuchName,
    /// The server answered that it cannot or will not tell, and why.
    Refused(String),
    Silence,
}

pub struct Found {
    pub records: Vec<(RecordType, Answer)>,
    /// The TXT records of `_dmarc.<domain>`.
    pub dmarc: Answer,
}

pub fn look_up(domain: &str, server: Option<SocketAddr>) -> Result<Found, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("Cannot start: {error}"))?
        .block_on(ask_all(domain, server))
}

async fn ask_all(domain: &str, server: Option<SocketAddr>) -> Result<Found, String> {
    let resolver = resolver(server)?;
    // The dot at the end keeps the computer's own search domains out of it.
    let ask = |name: String, kind| tokio::spawn(ask(resolver.clone(), name, kind));
    let dmarc = ask(format!("_dmarc.{domain}."), RecordType::TXT);
    let asked = TYPES.map(|kind| (kind, ask(format!("{domain}."), kind)));

    let mut records = Vec::new();
    for (kind, answer) in asked {
        records.push((kind, answer.await.unwrap_or(Answer::Silence)));
    }
    let dmarc = dmarc.await.unwrap_or(Answer::Silence);
    Ok(Found { records, dmarc })
}

fn resolver(server: Option<SocketAddr>) -> Result<TokioResolver, String> {
    let mut builder = match server {
        Some(server) => {
            TokioResolver::builder_with_config(only(server), TokioRuntimeProvider::default())
        }
        None => TokioResolver::builder_tokio().map_err(|_| {
            "Cannot find this computer's DNS server. Check the network connection, or enter a \
             server."
        })?,
    };
    let options = builder.options_mut();
    options.timeout = TRY;
    options.use_hosts_file = ResolveHosts::Never;
    // Otherwise the Windows firewall may ask the user about it.
    options.os_port_selection = cfg!(windows);
    builder
        .build()
        .map_err(|error| format!("Cannot start: {error}"))
}

fn only(server: SocketAddr) -> ResolverConfig {
    let mut config = NameServerConfig::udp_and_tcp(server.ip());
    for connection in &mut config.connections {
        connection.port = server.port();
    }
    ResolverConfig::from_name_servers(vec![config])
}

async fn ask(resolver: TokioResolver, name: String, kind: RecordType) -> Answer {
    match tokio::time::timeout(TOTAL, resolver.lookup(name, kind)).await {
        Ok(result) => read(result, kind),
        Err(_) => Answer::Silence,
    }
}

fn read(result: Result<Lookup, NetError>, kind: RecordType) -> Answer {
    match result {
        // An answer may also hold the CNAME records that led to it.
        Ok(lookup) => Answer::Records(sorted(
            lookup
                .answers()
                .iter()
                .map(|record| &record.data)
                .filter(|data| data.record_type() == kind),
        )),
        Err(NetError::Dns(DnsError::NoRecordsFound(none))) => match none.response_code {
            ResponseCode::NXDomain => Answer::NoSuchName,
            _ => Answer::Records(Vec::new()),
        },
        Err(NetError::Dns(DnsError::ResponseCode(code))) => {
            Answer::Refused(plain(code.to_string().as_bytes()))
        }
        Err(_) => Answer::Silence,
    }
}

/// Servers answer in a new order every time, so sort. Mail servers go by their priority.
fn sorted<'a>(records: impl Iterator<Item = &'a RData>) -> Vec<String> {
    let mut values: Vec<_> = records
        .map(|data| match data {
            RData::MX(mx) => (mx.preference, value(data)),
            _ => (0, value(data)),
        })
        .collect();
    values.sort();
    values.dedup();
    values.into_iter().map(|(_, text)| text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hickory_resolver::proto::rr::Name;
    use hickory_resolver::proto::rr::rdata::MX;

    #[test]
    fn sorts_mail_servers_by_priority() {
        let mx = |priority, name| RData::MX(MX::new(priority, Name::from_ascii(name).unwrap()));
        let records = [
            mx(100, "c.test."),
            mx(20, "b.test."),
            mx(5, "z.test."),
            mx(20, "a.test."),
        ];
        assert_eq!(
            sorted(records.iter()),
            ["5 z.test", "20 a.test", "20 b.test", "100 c.test"]
        );
    }
}
