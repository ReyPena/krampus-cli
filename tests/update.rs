//! Updates a copy of the real program from a server on this computer.
//! A release build only updates from GitHub, so these need a debug build.
#![cfg(all(unix, debug_assertions))]

mod server;

use std::path::PathBuf;
use std::process::Command;

use server::Server;
use sha2::{Digest, Sha256};

struct Test {
    folder: PathBuf,
    server: Server,
}

const NEW: &str = "#!/bin/sh\necho krampus 99.0.0\n";

impl Test {
    /// Outside of the build folder, where krampus does not replace itself.
    fn new(name: &str) -> Self {
        let id = std::process::id();
        let folder = std::env::temp_dir().join(format!("krampus-update-{id}-{name}"));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::copy(env!("CARGO_BIN_EXE_krampus"), folder.join("krampus")).unwrap();
        let server = Server::new();
        server.serve("/latest", r#"{ "tag_name": "v99.0.0", "other": 1 }"#);
        Self { folder, server }
    }

    /// Publishes a release with this program in it.
    fn publish(&self, program: &str) {
        let packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut files = tar::Builder::new(packer);
        for (name, text) in [("README.md", "read me"), ("krampus", program)] {
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            header.set_mode(0o755);
            files
                .append_data(&mut header, name, text.as_bytes())
                .unwrap();
        }
        let packed = files.into_inner().unwrap().finish().unwrap();
        let sum: String = Sha256::digest(&packed)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let mut sums = String::new();
        for system in ["linux", "macos"] {
            sums += &format!("{sum}  krampus-{system}.tar.gz\n");
            let path = format!("/download/v99.0.0/krampus-{system}.tar.gz");
            self.server.serve(&path, packed.clone());
        }
        self.server.serve("/download/v99.0.0/SHA256SUMS", sums);
    }

    fn krampus(&self, argument: &str) -> (bool, String) {
        let output = Command::new(self.folder.join("krampus"))
            .arg(argument)
            .env("KRAMPUS_HOME", self.folder.join("home"))
            .env("KRAMPUS_RELEASES", &self.server.address)
            .env("NO_PROXY", "127.0.0.1")
            .output()
            .unwrap();
        let text = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8(text).unwrap())
    }

    /// The update fails for this reason, and the old krampus still works.
    fn stays(&self, why: &str) {
        let (ok, text) = self.krampus("update");
        assert!(!ok && text.contains(why), "{text}");
        let old = concat!("krampus ", env!("CARGO_PKG_VERSION"), "\n");
        assert_eq!(self.krampus("--version"), (true, old.into()));
        let left = std::fs::read_dir(&self.folder).unwrap().count();
        assert_eq!(left, 1, "nothing is left behind");
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn has_a_download() -> bool {
    cfg!(any(
        target_os = "macos",
        all(target_os = "linux", target_arch = "x86_64")
    ))
}

#[test]
fn replaces_itself_with_the_newest() {
    if !has_a_download() {
        return;
    }
    let test = Test::new("works");
    test.publish(NEW);
    let (ok, text) = test.krampus("update");
    assert!(ok && text.contains("to 99.0.0"), "{text}");
    assert_eq!(test.krampus("--version"), (true, "krampus 99.0.0\n".into()));
}

#[test]
fn a_link_to_krampus_stays_a_link() {
    if !has_a_download() {
        return;
    }
    let test = Test::new("link");
    test.publish(NEW);
    std::fs::rename(test.folder.join("krampus"), test.folder.join("real")).unwrap();
    std::os::unix::fs::symlink(test.folder.join("real"), test.folder.join("krampus")).unwrap();
    assert!(test.krampus("update").0);
    assert!(test.folder.join("krampus").is_symlink());
    assert_eq!(
        std::fs::read_to_string(test.folder.join("real")).unwrap(),
        NEW
    );
}

#[test]
fn only_a_higher_version_is_an_update() {
    let test = Test::new("lower");
    for version in ["v0.0.1", concat!("v", env!("CARGO_PKG_VERSION"))] {
        let latest = format!(r#"{{ "tag_name": "{version}" }}"#);
        test.server.serve("/latest", latest);
        let (ok, text) = test.krampus("update");
        assert!(ok && text.contains("is the newest version"), "{text}");
    }
    test.server.serve("/latest", r#"{ "tag_name": "../99" }"#);
    test.stays("not a version");
}

#[test]
fn a_bad_update_changes_nothing() {
    if !has_a_download() {
        return;
    }
    let test = Test::new("bad");
    test.stays("There is nothing at");
    test.publish("#!/bin/sh\nexit 1\n");
    test.stays("does not start");
    test.publish("#!/bin/sh\necho krampus 98.0.0\n");
    test.stays("does not start");
    test.publish("not a program");
    test.stays("does not start");

    test.publish(NEW);
    for system in ["linux", "macos"] {
        let path = format!("/download/v99.0.0/krampus-{system}.tar.gz");
        test.server.serve(&path, "something else");
    }
    test.stays("does not match its checksum");
    test.server
        .serve("/download/v99.0.0/SHA256SUMS", "aaa  other\n");
    test.stays("has no checksum");
}
