//! Finds the newest krampus and puts it in the place of this one.

use std::io::Read;
use std::path::Path;
use std::process::Command;

use flate2::read::GzDecoder;
use semver::Version;
use serde::Deserialize;

use crate::fetch;

const REPO: &str = "https://github.com/ReyPena/krampus-cli";
const PROGRAM_LIMIT: u64 = 200 * 1024 * 1024;

/// Where releases are published.
pub struct Releases {
    newest: String,
    downloads: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

pub fn current() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("cargo checks the version")
}

impl Default for Releases {
    fn default() -> Self {
        // For the tests. A released krampus only ever looks at its own repo.
        if cfg!(debug_assertions)
            && let Ok(server) = std::env::var("KRAMPUS_RELEASES")
        {
            return Self::at(&server);
        }
        Self {
            newest: "https://api.github.com/repos/ReyPena/krampus-cli/releases/latest".into(),
            downloads: format!("{REPO}/releases/download"),
        }
    }
}

impl Releases {
    pub fn at(server: &str) -> Self {
        Self {
            newest: format!("{server}/latest"),
            downloads: format!("{server}/download"),
        }
    }

    pub fn newest(&self) -> Result<Version, String> {
        let release: Release = serde_json::from_str(&fetch::text(&self.newest)?)
            .map_err(|error| format!("Cannot read the newest release: {error}"))?;
        let version = release.tag_name.trim_start_matches('v');
        Version::parse(version)
            .map_err(|_| format!("{:?} is not a version of krampus.", release.tag_name))
    }

    /// Replaces the program at `path`. When anything goes wrong, the old one is still there.
    pub fn install(&self, version: &Version, path: &Path) -> Result<(), String> {
        can_replace(path)?;
        let file = download_name().ok_or_else(|| {
            format!(
                "There is no ready-made krampus for this system. See {REPO}/releases/tag/v{version}"
            )
        })?;
        let folder = format!("{}/v{version}", self.downloads);
        let sums = fetch::text(&format!("{folder}/SHA256SUMS"))?;
        let sum = checksum(&sums, &file)
            .ok_or_else(|| format!("krampus {version} has no checksum for {file}."))?;
        let packed = fetch::checked(&format!("{folder}/{file}"), sum)?;
        let program = unpack(&packed)?;
        fetch::put_program(path, &program, |new| starts(new, version)).map_err(|problem| {
            format!("{problem}\nThis krampus was not changed. Get the new one at {REPO}/releases/tag/v{version}")
        })
    }
}

/// Such as `krampus-macos.tar.gz`.
fn download_name() -> Option<String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", _) => Some("krampus-macos.tar.gz".into()),
        ("linux", "x86_64") => Some("krampus-linux.tar.gz".into()),
        _ => None,
    }
}

/// Leaves alone a krampus that cargo made, because cargo would not know about the change.
fn can_replace(path: &Path) -> Result<(), String> {
    let cargo_installed = path
        .parent()
        .filter(|folder| folder.ends_with("bin"))
        .and_then(Path::parent)
        .is_some_and(|folder| folder.join(".crates.toml").exists());
    if cargo_installed {
        return Err(format!(
            "This krampus was installed with cargo. Update it with: cargo install --git {REPO}"
        ));
    }
    // target/debug/krampus, or target/<system>/release/krampus.
    let built = path
        .ancestors()
        .skip(2)
        .take(2)
        .any(|folder| folder.join("CACHEDIR.TAG").exists());
    if built {
        return Err(
            "This krampus was built from source. Get the new source and build it again.".into(),
        );
    }
    Ok(())
}

/// Finds a file in the output of `sha256sum`.
fn checksum<'a>(sums: &'a str, file: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (sum, name) = line.split_once(char::is_whitespace)?;
        (name.trim_start().trim_start_matches('*') == file).then_some(sum)
    })
}

/// Takes only the program out of the download.
fn unpack(packed: &[u8]) -> Result<Vec<u8>, String> {
    let broken = |error| format!("Cannot unpack the new krampus: {error}");
    let mut files = tar::Archive::new(GzDecoder::new(packed));
    for file in files.entries().map_err(broken)? {
        let file = file.map_err(broken)?;
        if file.path().map_err(broken)? == Path::new("krampus") {
            let mut program = Vec::new();
            file.take(PROGRAM_LIMIT)
                .read_to_end(&mut program)
                .map_err(broken)?;
            return Ok(program);
        }
    }
    Err("There is no krampus in the download.".into())
}

fn starts(program: &Path, version: &Version) -> Result<(), String> {
    let output = Command::new(program)
        .arg("--version")
        .output()
        .map_err(|error| format!("The new krampus does not start: {error}"))?;
    let said = String::from_utf8_lossy(&output.stdout);
    if output.status.success() && said.trim() == format!("krampus {version}") {
        Ok(())
    } else {
        Err("The new krampus does not start as it should.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use std::fs;

    #[test]
    fn finds_the_checksum_of_the_right_file() {
        let sums = "aaa  krampus-linux.tar.gz\nbbb *krampus-macos.tar.gz\n";
        assert_eq!(checksum(sums, "krampus-linux.tar.gz"), Some("aaa"));
        assert_eq!(checksum(sums, "krampus-macos.tar.gz"), Some("bbb"));
        assert_eq!(checksum(sums, "krampus"), None);
    }

    #[test]
    fn leaves_a_krampus_from_cargo_alone() {
        let folder = Store::for_test("from-cargo").0;
        for name in ["bin", "target/debug", "target/linux/release", "home/tools"] {
            fs::create_dir_all(folder.join(name)).unwrap();
        }
        fs::write(folder.join(".crates.toml"), "").unwrap();
        fs::write(folder.join("target/CACHEDIR.TAG"), "").unwrap();
        let why = |path: &str| can_replace(&folder.join(path)).unwrap_err();
        assert!(why("bin/krampus").contains("cargo install"));
        assert!(why("target/debug/krampus").contains("from source"));
        assert!(why("target/linux/release/krampus").contains("from source"));
        assert_eq!(can_replace(&folder.join("home/tools/krampus")), Ok(()));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn refuses_a_download_without_krampus() {
        assert!(unpack(b"not packed").is_err());
        let packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let empty = tar::Builder::new(packer).into_inner().unwrap();
        assert!(unpack(&empty.finish().unwrap()).is_err());
    }
}
