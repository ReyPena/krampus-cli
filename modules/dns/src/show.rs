//! Writes what was found as text for the terminal.

use hickory_resolver::proto::rr::{Name, RData, RecordType};

use crate::lookup::{Answer, Found};
use crate::mail;

const WIDTH: usize = 80;
/// Fits the longest type, CNAME, and two spaces.
const LABEL: usize = 7;

/// Everything about the domain, or a problem when there is nothing to show.
pub fn report(domain: &str, from: &str, found: &Found) -> Result<String, String> {
    let mut lines = Vec::new();
    let mut unknown = Vec::new();
    for (kind, answer) in &found.records {
        match answer {
            Answer::Records(values) => lines.extend(group(*kind, values)),
            Answer::NoSuchName => {}
            Answer::Refused(_) | Answer::Silence => unknown.push(kind.to_string()),
        }
    }
    if lines.is_empty() {
        return Err(why_nothing(domain, from, found));
    }
    lines.insert(0, format!("DNS records of {domain}"));
    lines.insert(1, format!("Asked {from}\n"));
    if !unknown.is_empty() {
        lines.push(format!(
            "\nNo answer about {}. Try again.",
            unknown.join(", ")
        ));
    }

    let txt = found
        .records
        .iter()
        .find(|(kind, _)| *kind == RecordType::TXT);
    let spf = mail::spf(txt.map_or(&Answer::Silence, |(_, answer)| answer));
    lines.push("\nProtection against fake mail".into());
    lines.extend(row("SPF", &spf));
    lines.extend(row("DMARC", &mail::dmarc(&found.dmarc)));
    Ok(lines.join("\n"))
}

fn why_nothing(domain: &str, from: &str, found: &Found) -> String {
    let answers = || found.records.iter().map(|(_, answer)| answer);
    if answers().any(|answer| *answer == Answer::NoSuchName) {
        return format!("{domain} does not exist. Check the spelling.");
    }
    let refused = answers().find_map(|answer| match answer {
        Answer::Refused(why) => Some(why),
        _ => None,
    });
    if let Some(why) = refused {
        return format!("Asked {from}, but it cannot tell: {why}.\nTry another DNS server.");
    }
    if answers().any(|answer| *answer == Answer::Silence) {
        return format!(
            "No answer from {from}.\nCheck the network connection, or try another DNS server."
        );
    }
    format!("{domain} exists, but has no records of the types this tool looks up.")
}

/// All records of one type. Only the first line names the type.
fn group(kind: RecordType, values: &[String]) -> Vec<String> {
    let kind = kind.to_string();
    values
        .iter()
        .enumerate()
        .flat_map(|(index, value)| row(if index == 0 { &kind } else { "" }, value))
        .collect()
}

/// A label and a text next to it, on as many lines as it needs.
fn row(label: &str, text: &str) -> Vec<String> {
    wrap(text, WIDTH - LABEL)
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let label = if index == 0 { label } else { "" };
            format!("{label:<LABEL$}{line}").trim_end().to_string()
        })
        .collect()
}

/// Breaks plain text at spaces, or anywhere when a word is too long for a line.
fn wrap(text: &str, width: usize) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut rest = text;
    while rest.len() > width {
        let end = match rest[..=width].rfind(' ') {
            Some(space) if space > 0 => space,
            _ => width,
        };
        lines.push(&rest[..end]);
        rest = rest[end..].trim_start();
    }
    lines.push(rest);
    lines
}

/// The value of a record as plain text.
pub fn value(data: &RData) -> String {
    match data {
        RData::A(ip) => ip.to_string(),
        RData::AAAA(ip) => ip.to_string(),
        RData::CNAME(to) => name(to),
        RData::MX(mx) if mx.exchange.is_root() => "none, this domain takes no mail".into(),
        RData::MX(mx) => format!("{} {}", mx.preference, name(&mx.exchange)),
        RData::NS(server) => name(server),
        // A long text comes in pieces that belong together.
        RData::TXT(txt) => plain(&txt.txt_data.concat()),
        RData::SOA(soa) => format!(
            "{}, contact {}, serial {}",
            name(&soa.mname),
            name(&soa.rname),
            soa.serial
        ),
        RData::CAA(caa) => format!("{} {}", plain(caa.tag.as_bytes()), plain(&caa.value)),
        other => plain(other.to_string().as_bytes()),
    }
}

fn name(name: &Name) -> String {
    let text = plain(name.to_ascii().as_bytes());
    match text.strip_suffix('.') {
        Some(short) if !short.is_empty() => short.to_string(),
        _ => text,
    }
}

/// Records come from strangers, and could move the cursor or hide text. Anything that is not a
/// plain character is shown as its number, like `\x1b`.
pub fn plain(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| match byte {
            b' '..=b'~' => char::from(*byte).to_string(),
            _ => format!("\\x{byte:02x}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hickory_resolver::proto::rr::rdata::{CAA, MX, SOA, TXT};

    fn records(values: &[&str]) -> Answer {
        Answer::Records(values.iter().map(|value| value.to_string()).collect())
    }

    fn found(records: Vec<(RecordType, Answer)>) -> Found {
        Found {
            records,
            dmarc: Answer::NoSuchName,
        }
    }

    #[test]
    fn groups_and_aligns() {
        let mut found = found(vec![
            (RecordType::A, records(&["192.0.2.1", "192.0.2.2"])),
            (RecordType::AAAA, records(&[])),
            (RecordType::CNAME, Answer::Silence),
            (RecordType::TXT, records(&["v=spf1 -all"])),
        ]);
        found.dmarc = records(&["v=DMARC1; p=reject"]);
        let expected = "\
DNS records of a.test
Asked 127.0.0.1:53

A      192.0.2.1
       192.0.2.2
TXT    v=spf1 -all

No answer about CNAME. Try again.

Protection against fake mail
SPF    there. It lists which servers may send mail for this domain.
DMARC  there. It asks to refuse fake mail (p=reject).";
        assert_eq!(report("a.test", "127.0.0.1:53", &found).unwrap(), expected);
    }

    #[test]
    fn tells_why_there_is_nothing() {
        let problem = |answers: &[Answer]| {
            let types = [RecordType::A, RecordType::MX];
            let records = types.into_iter().zip(answers.iter().cloned()).collect();
            report("a.test", "1.2.3.4:53", &found(records)).unwrap_err()
        };
        let none = records(&[]);
        assert!(problem(&[Answer::NoSuchName, Answer::Silence]).contains("does not exist"));
        assert!(problem(&[none.clone(), Answer::Silence]).starts_with("No answer from 1.2.3.4"));
        assert!(problem(&[Answer::Silence, Answer::Refused("no".into())]).contains("tell: no."));
        assert!(problem(&[none.clone(), none]).contains("has no records"));
    }

    #[test]
    fn wraps_long_text() {
        assert_eq!(wrap("", 5), [""]);
        assert_eq!(wrap("one two", 7), ["one two"]);
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("abcdefgh", 5), ["abcde", "fgh"]);
        let lines = row("TXT", &"long words ".repeat(50));
        assert!(lines.iter().all(|line| line.len() <= WIDTH));
        assert!(lines[1].starts_with("       words long"));
    }

    #[test]
    fn hides_control_characters() {
        let txt = TXT::try_new(
            ["a\x1b[2J", "\u{9b}\u{202e}\r\n"]
                .map(str::as_bytes)
                .into_iter(),
        )
        .unwrap();
        assert_eq!(
            value(&RData::TXT(txt)),
            r"a\x1b[2J\xc2\x9b\xe2\x80\xae\x0d\x0a"
        );
        let evil = Name::from_labels([&b"a\x1b[2J"[..], b"test"]).unwrap();
        assert!(!name(&evil).contains('\x1b'));
    }

    #[test]
    fn writes_values() {
        let dns = |text: &str| Name::from_ascii(text).unwrap();
        for (data, expected) in [
            (RData::MX(MX::new(10, dns("mx.a.test."))), "10 mx.a.test"),
            (
                RData::MX(MX::new(0, Name::root())),
                "none, this domain takes no mail",
            ),
            (
                RData::SOA(SOA::new(
                    dns("ns.a.test."),
                    dns("me.a.test."),
                    7,
                    1,
                    1,
                    1,
                    1,
                )),
                "ns.a.test, contact me.a.test, serial 7",
            ),
            (
                RData::CAA(CAA::new_issue(false, Some(dns("ca.test")), Vec::new())),
                "issue ca.test",
            ),
        ] {
            assert_eq!(value(&data), expected);
        }
    }
}
