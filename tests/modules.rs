//! Adds, installs and removes modules with the real program, from a server on this computer.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const PROGRAM: &[u8] = b"#!/bin/sh\ntouch it-ran\n";

/// A user with an empty krampus folder, and a server with the files of a source.
struct Test {
    home: PathBuf,
    address: String,
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

impl Test {
    fn new(name: &str) -> Self {
        let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("modules-{name}"));
        let _ = std::fs::remove_dir_all(&home);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let files: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::default();
        let served = files.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let first = lines.next().unwrap().unwrap();
                while lines.next().is_some_and(|line| !line.unwrap().is_empty()) {}
                let path = first.split(' ').nth(1).unwrap();
                let (status, body) = match served.lock().unwrap().get(path) {
                    Some(body) => ("200 OK", body.clone()),
                    None => ("404 Not Found", Vec::new()),
                };
                let size = body.len();
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        Self {
            home,
            address,
            files,
        }
    }

    fn serve(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.files.lock().unwrap().insert(path.into(), body.into());
    }

    fn module(&self, name: &str, version: &str) -> Value {
        let system = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        let sha256: String = Sha256::digest(PROGRAM)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        json!({
            "name": name, "category": "test", "about": "Does a test", "version": version,
            "binaries": { system: { "url": format!("{}/program", self.address), "sha256": sha256 } }
        })
    }

    /// Offers these modules at `path` and adds it as a source.
    fn add(&self, path: &str, modules: Value) {
        self.serve("/program", PROGRAM);
        self.serve(path, json!({ "modules": modules }).to_string());
        let added = self.run(&["add", &format!("{}{path}", self.address), "--yes"]);
        assert!(added.0, "{}", added.1);
    }

    /// Whether it worked, and everything it printed.
    fn run(&self, arguments: &[&str]) -> (bool, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_krampus"))
            .arg("modules")
            .args(arguments)
            .env("KRAMPUS_HOME", &self.home)
            .env("NO_PROXY", "127.0.0.1")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let text = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8(text).unwrap())
    }

    fn fails(&self, arguments: &[&str], why: &str) {
        let (ok, text) = self.run(arguments);
        assert!(!ok && text.contains(why), "{text}");
    }

    fn works(&self, arguments: &[&str], shows: &str) {
        let (ok, text) = self.run(arguments);
        assert!(ok && text.contains(shows), "{text}");
    }

    fn program(&self, name: &str) -> PathBuf {
        let file = format!("krampus-{name}{}", std::env::consts::EXE_SUFFIX);
        self.home.join("modules").join(file)
    }

    fn source(&self, path: &str) -> String {
        format!("{}{path}", self.address.trim_start_matches("http://"))
    }
}

#[test]
fn looking_changes_nothing() {
    let test = Test::new("looking");
    test.works(&["list"], "No sources yet");
    test.fails(&["install", "scan"], "No sources yet");
    test.fails(&["remove", "scan"], "no module or source");
    assert!(!test.home.exists());
}

#[test]
fn adds_installs_and_removes() {
    let test = Test::new("whole");
    test.add("/krampus.json", json!([test.module("scan", "0.1.0")]));
    test.works(&["list"], "Does a test");
    assert!(!test.program("scan").exists(), "adding downloads nothing");

    test.works(&["install", "scan"], "Its checksum matches");
    assert_eq!(std::fs::read(test.program("scan")).unwrap(), PROGRAM);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(test.program("scan"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
    }
    test.works(&["list"], "installed");
    test.works(&["install", "scan"], "already installed");

    let source = test.source("/krampus.json");
    test.fails(&["remove", &source], "Remove the modules");
    test.works(&["remove", "scan"], "Removed scan");
    assert!(!test.program("scan").exists());
    test.works(&["remove", &source], "Removed");
    test.works(&["list"], "No sources yet");
}

#[test]
fn a_source_needs_a_yes() {
    let test = Test::new("trust");
    test.serve("/krampus.json", json!({ "modules": [] }).to_string());
    let address = format!("{}/krampus.json", test.address);
    // Nobody can say yes here.
    test.fails(&["add", &address], "not reviewed");
    assert!(!test.home.exists());
    test.works(&["add", &address, "--yes"], "Added");
    test.fails(&["add", &address, "--yes"], "already added");
}

#[test]
fn a_wrong_checksum_installs_nothing_and_keeps_the_old_one() {
    let test = Test::new("checksum");
    test.add("/krampus.json", json!([test.module("scan", "0.1.0")]));
    test.serve("/program", "something else");
    test.fails(&["install", "scan"], "does not match its checksum");
    let left = std::fs::read_dir(test.home.join("modules"))
        .unwrap()
        .count();
    assert_eq!(left, 0);

    test.serve("/program", PROGRAM);
    test.works(&["install", "scan"], "Installed");
    let newer = json!({ "modules": [test.module("scan", "0.2.0")] });
    test.serve("/krampus.json", newer.to_string());
    test.works(&["list"], "0.1.0 installed");
    test.serve("/program", "something else");
    test.fails(&["install", "scan"], "does not match its checksum");
    assert_eq!(std::fs::read(test.program("scan")).unwrap(), PROGRAM);
    test.works(&["list"], "0.1.0 installed");

    test.serve("/program", PROGRAM);
    test.works(&["install", "scan"], "Installed");
    let (_, list) = test.run(&["list"]);
    assert!(
        list.contains("installed") && !list.contains("0.1.0"),
        "{list}"
    );
}

#[test]
fn installing_never_runs_the_program() {
    let test = Test::new("no-run");
    test.add("/krampus.json", json!([test.module("scan", "0.1.0")]));
    test.works(&["install", "scan"], "Installed");
    test.works(&["list"], "scan");
    for folder in [test.home.join("modules"), test.home.clone(), ".".into()] {
        assert!(!folder.join("it-ran").exists());
    }
}

#[test]
fn two_sources_with_the_same_module_need_a_choice() {
    let test = Test::new("two");
    test.add("/a.json", json!([test.module("scan", "0.1.0")]));
    test.add("/b.json", json!([test.module("scan", "9.0.0")]));
    let (a, b) = (test.source("/a.json"), test.source("/b.json"));
    test.fails(&["install", "scan"], "more than one source");
    test.fails(
        &["install", "scan", "--from", "nowhere"],
        "no source called",
    );
    test.works(&["install", "scan", "--from", &a], "Installed");
    test.fails(&["install", "scan", "--from", &b], "already installed from");
}

#[test]
fn refuses_what_cannot_be_installed() {
    let test = Test::new("refuse");
    let mut other = test.module("other", "0.1.0");
    other["binaries"] = json!({});
    let modules = json!([
        test.module("ports", "1.0.0"),
        test.module("modules", "1.0.0"),
        other
    ]);
    test.add("/krampus.json", modules);
    test.fails(&["install", "ports"], "already has its own");
    test.fails(&["install", "modules"], "already has its own");
    test.fails(&["install", "other"], "has no program for");
    test.fails(&["install", "nothing"], "no module called");
}

#[test]
fn explains_broken_and_missing_lists() {
    let test = Test::new("broken");
    let address = format!("{}/krampus.json", test.address);
    test.fails(&["add", &address, "--yes"], "There is nothing at");
    test.serve("/krampus.json", "<html>");
    test.fails(&["add", &address, "--yes"], "is broken");
    test.serve("/krampus.json", " ".repeat(1024 * 1024 + 1));
    test.fails(&["add", &address, "--yes"], "Cannot read");
    assert!(!test.home.exists());
}

#[test]
fn a_source_that_is_gone_still_shows_what_is_installed() {
    let test = Test::new("gone");
    test.add("/krampus.json", json!([test.module("scan", "0.1.0")]));
    test.works(&["install", "scan"], "Installed");
    test.files.lock().unwrap().clear();
    test.works(&["list"], "There is nothing at");
    test.works(&["list"], "Does a test");
    test.works(&["remove", "scan"], "Removed");
}

#[test]
fn a_damaged_file_is_reported_and_kept() {
    let test = Test::new("damaged");
    std::fs::create_dir_all(&test.home).unwrap();
    let file = test.home.join("modules.json");
    std::fs::write(&file, "{").unwrap();
    test.fails(&["list"], "is damaged");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{");
}
