//! Runs the real program against a tiny DNS server on this computer.

use std::io::Write;
use std::net::UdpSocket;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;

const OK: u8 = 0;
const SERVER_FAILURE: u8 = 2;
const NO_SUCH_NAME: u8 = 3;

const A: u16 = 1;
const MX: u16 = 15;
const TXT: u16 = 16;

/// A code, and the data of every record in the answer.
type Reply = (u8, Vec<Vec<u8>>);

/// Answers every question with what `reply` returns for its name and type.
fn serve(reply: fn(&str, u16) -> Reply) -> String {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let address = socket.local_addr().unwrap().to_string();
    thread::spawn(move || {
        let mut buffer = [0; 1500];
        while let Ok((length, client)) = socket.recv_from(&mut buffer) {
            let (name, kind, end) = question(&buffer[..length]);
            let (code, records) = reply(&name, kind);
            let message = answer(&buffer[..end], kind, code, &records);
            socket.send_to(&message, client).unwrap();
        }
    });
    address
}

/// The name and type that are asked for, and where the question ends.
fn question(message: &[u8]) -> (String, u16, usize) {
    let mut labels = Vec::new();
    let mut at = 12;
    while message[at] > 0 {
        let end = at + 1 + usize::from(message[at]);
        labels.push(String::from_utf8_lossy(&message[at + 1..end]).into_owned());
        at = end;
    }
    let kind = u16::from_be_bytes([message[at + 1], message[at + 2]]);
    (labels.join("."), kind, at + 5)
}

fn answer(question: &[u8], kind: u16, code: u8, records: &[Vec<u8>]) -> Vec<u8> {
    let mut message = question[..2].to_vec();
    message.extend([0x81, 0x80 | code, 0, 1, 0, records.len() as u8, 0, 0, 0, 0]);
    message.extend(&question[12..]);
    for data in records {
        message.extend([0xc0, 12]); // the name in the question
        message.extend(kind.to_be_bytes());
        message.extend([0, 1, 0, 0, 0, 60]); // internet, for a minute
        message.extend((data.len() as u16).to_be_bytes());
        message.extend(data);
    }
    message
}

fn text(value: &str) -> Vec<u8> {
    [&[value.len() as u8], value.as_bytes()].concat()
}

fn look_up(domain: &str, server: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_krampus-dns"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let answers = json!({ "answers": { "domain": domain, "server": server } });
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(answers.to_string().as_bytes()).unwrap();
    drop(stdin);
    child.wait_with_output().unwrap()
}

fn problem(output: &Output) -> String {
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[test]
fn shows_records() {
    let server = serve(|name, kind| match (name, kind) {
        ("a.test", A) => (OK, vec![vec![192, 0, 2, 2], vec![192, 0, 2, 1]]),
        ("a.test", MX) => (OK, vec![b"\0\x0a\x02mx\x01a\x04test\0".to_vec()]),
        ("a.test", TXT) => (OK, vec![text("v=spf1 -all"), text("bad\x1b[2J\x07")]),
        ("a.test", _) => (OK, vec![]),
        ("_dmarc.a.test", TXT) => (OK, vec![text("v=DMARC1; p=none")]),
        _ => (NO_SUCH_NAME, vec![]),
    });
    let output = look_up("a.test", &server);
    let expected = format!(
        r"DNS records of a.test
Asked {server}

A      192.0.2.1
       192.0.2.2
MX     10 mx.a.test
TXT    bad\x1b[2J\x07
       v=spf1 -all

Protection against fake mail
SPF    there. It lists which servers may send mail for this domain.
DMARC  there, but it only watches: fake mail still arrives (p=none).
"
    );
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
    assert!(output.status.success());
}

#[test]
fn tells_a_missing_name_from_one_without_records() {
    let server = serve(|name, _| match name {
        "empty.test" => (OK, vec![]),
        _ => (NO_SUCH_NAME, vec![]),
    });
    let missing = problem(&look_up("missing.test", &server));
    assert!(missing.contains("does not exist"), "{missing}");
    let empty = problem(&look_up("empty.test", &server));
    assert!(empty.contains("exists, but has no records"), "{empty}");
}

#[test]
fn tells_when_the_server_fails() {
    let server = serve(|_, _| (SERVER_FAILURE, vec![]));
    let failed = problem(&look_up("a.test", &server));
    assert!(failed.contains("cannot tell"), "{failed}");
}

#[test]
fn gives_up_on_a_silent_server() {
    // It gets the questions, and nobody reads them.
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let server = socket.local_addr().unwrap().to_string();
    let start = Instant::now();
    let silent = problem(&look_up("a.test", &server));
    assert!(silent.starts_with("No answer from 127.0.0.1"), "{silent}");
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn explains_wrong_answers() {
    // Nothing is asked, so no server is needed.
    let link = problem(&look_up("https://a.test/page", "127.0.0.1:1"));
    assert!(link.contains("without the rest: a.test"), "{link}");
    let server = problem(&look_up("a.test", "dns.test"));
    assert!(server.contains("IP address"), "{server}");
}
