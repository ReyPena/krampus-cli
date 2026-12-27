//! Downloads, with a limit on how much and how long.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};
use ureq::{Agent, Error};

use super::manifest::{Binary, is_local};

const LIST_LIMIT: u64 = 1024 * 1024;
const PROGRAM_LIMIT: u64 = 200 * 1024 * 1024;

pub fn list(url: &str) -> Result<String, String> {
    let mut text = String::new();
    get(url, LIST_LIMIT, Duration::from_secs(20))?
        .read_to_string(&mut text)
        .map_err(|error| format!("Cannot read {url}: {error}"))?;
    Ok(text)
}

/// Puts a program at `path`, only once all of it has arrived and matches its checksum.
pub fn program(binary: &Binary, path: &Path) -> Result<(), String> {
    let part = path.with_extension("part");
    let result = download(binary, &part).and_then(|()| {
        fs::rename(&part, path).map_err(|error| format!("Cannot save {}: {error}", path.display()))
    });
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

fn download(binary: &Binary, part: &Path) -> Result<(), String> {
    let mut body = get(&binary.url, PROGRAM_LIMIT, Duration::from_secs(600))?;
    let cannot_save = |error| format!("Cannot save {}: {error}", part.display());
    let mut file = File::create(part).map_err(cannot_save)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let size = body
            .read(&mut buffer)
            .map_err(|error| format!("The download stopped: {error}"))?;
        if size == 0 {
            break;
        }
        hash.update(&buffer[..size]);
        file.write_all(&buffer[..size]).map_err(cannot_save)?;
    }
    if !matches(hash, binary) {
        return Err("The download does not match its checksum, so it was thrown away.".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o755))
            .map_err(cannot_save)?;
    }
    file.sync_all().map_err(cannot_save)
}

/// Whether the file is still the program that was downloaded.
pub fn is_intact(binary: &Binary, path: &Path) -> bool {
    fs::read(path).is_ok_and(|program| matches(Sha256::new_with_prefix(program), binary))
}

fn matches(hash: Sha256, binary: &Binary) -> bool {
    let found: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    found.eq_ignore_ascii_case(&binary.sha256)
}

fn get(url: &str, limit: u64, time: Duration) -> Result<impl Read, String> {
    let agent: Agent = Agent::config_builder()
        .https_only(!is_local(url))
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(time))
        .user_agent("krampus")
        .build()
        .into();
    let response = agent.get(url).call().map_err(|error| match error {
        Error::StatusCode(404) => format!("There is nothing at {url}"),
        Error::HostNotFound | Error::ConnectionFailed | Error::Timeout(_) => {
            format!("Cannot reach {url}. Check your connection and try again.")
        }
        error => format!("Cannot get {url}: {error}"),
    })?;
    Ok(response
        .into_body()
        .into_with_config()
        .limit(limit)
        .reader())
}
