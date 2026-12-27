//! Runs the module as krampus does: answers go in, text comes out.

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

const FOLDER: &str = env!("CARGO_TARGET_TMPDIR");

/// MD5 of "abc".
const MD5: &str = "900150983cd24fb0d6963f7d28e17f72";

/// Whether it worked, what it printed and what it said was wrong.
type Outcome = (bool, String, String);

fn module() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_krampus-hash"));
    command
        .current_dir(FOLDER)
        .env("HOME", FOLDER)
        .env("USERPROFILE", FOLDER);
    command
}

fn send(input: &str) -> Outcome {
    let mut child = module()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    (
        output.status.success(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

fn test(hash: &str, wordlist: &str) -> Outcome {
    send(&format!(
        r#"{{"answers":{{"hash":"{hash}","wordlist":"{wordlist}"}}}}"#
    ))
}

fn save(name: &str, words: &[u8]) {
    fs::write(format!("{FOLDER}/{name}"), words).unwrap();
}

#[test]
fn names_a_hash() {
    let expected = "Type   MD5 (or NTLM, which looks the same)\n";
    let only_hash = format!(r#"{{"answers":{{"hash":"{MD5}"}}}}"#);
    for outcome in [send(&only_hash), test(MD5, "")] {
        assert_eq!(outcome, (true, expected.into(), String::new()));
    }
}

#[test]
fn finds_a_word() {
    save("found.txt", b"one\nabc\n");
    for path in ["found.txt", "~/found.txt"] {
        let (worked, shown, problem) = test(MD5, path);
        assert!(worked, "{path}: {problem}");
        assert!(shown.ends_with("\nMatch  abc\n"), "{shown}");
    }
}

#[test]
fn finds_no_word() {
    save("none.txt", b"one\ntwo\n");
    let (worked, shown, _) = test(MD5, "none.txt");
    assert!(worked);
    assert!(shown.ends_with("\nMatch  none in 2 words\n"), "{shown}");
}

#[test]
fn never_prints_control_characters() {
    save("strange.txt", b"\x1b[2J\n");
    // MD5 of the word in the file.
    let (worked, shown, _) = test("84fc620ddf5d285f4d15bfe440da1100", "strange.txt");
    assert!(worked);
    assert!(shown.ends_with("\nMatch  \\u{1b}[2J\n"), "{shown:?}");
}

#[test]
fn says_when_the_word_list_is_missing() {
    let (worked, _, problem) = test(MD5, "missing.txt");
    assert!(!worked);
    assert!(
        problem.starts_with("Cannot open missing.txt: "),
        "{problem}"
    );
}

#[test]
fn only_names_password_hashes() {
    let (worked, shown, problem) = test("$2b$12$abcdefghijklmnopqrstuv", "missing.txt");
    assert!(!worked);
    assert_eq!(shown, "Type   bcrypt\n");
    assert_eq!(
        problem,
        "Krampus can only test MD5, SHA-1 and SHA-2 hashes.\n"
    );
}

#[test]
fn needs_a_hash() {
    let expected = (false, String::new(), "Enter a hash.\n".into());
    assert_eq!(send(r#"{"answers":{}}"#), expected);
}

#[test]
fn refuses_broken_input() {
    let (worked, shown, problem) = send("{");
    assert!(!worked);
    assert_eq!(shown, "");
    assert!(
        problem.starts_with("Cannot read the answers: "),
        "{problem}"
    );
}

#[test]
fn describes_itself() {
    let output = module().arg("--describe").output().unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    let version = format!(r#""version": "{}""#, env!("CARGO_PKG_VERSION"));
    for part in [
        r#""name": "hash""#,
        &version,
        r#""questions": ["#,
        r#""name": "wordlist""#,
    ] {
        assert!(text.contains(part), "{part} is not in {text}");
    }
    // The module reads JSON itself: it only gets as far as missing answers when the text is valid.
    assert_eq!(send(&text).2, "There are no answers.\n");
}

#[test]
fn stops_quietly_when_nobody_reads_on() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_krampus-hash"))
        .arg("--describe")
        .stdin(std::process::Stdio::null())
        .stdout(writer)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    assert!(output.status.success());
}
