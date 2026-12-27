//! Downloads, with a limit on how much and how long.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};
use ureq::http::Uri;
use ureq::{Agent, Error};

const TEXT_LIMIT: u64 = 1024 * 1024;
const PROGRAM_LIMIT: u64 = 200 * 1024 * 1024;

pub fn text(url: &str) -> Result<String, String> {
    let bytes = get(url, TEXT_LIMIT, Duration::from_secs(20))?;
    String::from_utf8(bytes).map_err(|_| format!("Cannot read {url}: it is not text."))
}

/// Downloads a file and refuses it when it does not match its checksum.
pub fn checked(url: &str, sha256: &str) -> Result<Vec<u8>, String> {
    let bytes = get(url, PROGRAM_LIMIT, Duration::from_secs(600))?;
    if matches(&bytes, sha256) {
        Ok(bytes)
    } else {
        Err("The download does not match its checksum, so it was thrown away.".into())
    }
}

/// Whether the file is still the one that was downloaded.
pub fn is_intact(path: &Path, sha256: &str) -> bool {
    fs::read(path).is_ok_and(|bytes| matches(&bytes, sha256))
}

/// Writes a program next to `path` and swaps it in when it is complete and `works`.
///
/// Until then the old program stays as it is.
pub fn put_program(
    path: &Path,
    bytes: &[u8],
    works: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let cannot_save = |error| format!("Cannot save {}: {error}", path.display());
    let new = path.with_extension(format!("new{}", std::process::id()));
    let write = || {
        fs::write(&new, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&new, fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    };
    let result = write()
        .map_err(cannot_save)
        .and_then(|()| works(&new))
        .and_then(|()| fs::rename(&new, path).map_err(cannot_save));
    if result.is_err() {
        let _ = fs::remove_file(&new);
    }
    result
}

/// Whether this is a server on this computer. Only those may do without https.
pub fn is_local(url: &str) -> bool {
    let Ok(uri) = url.parse::<Uri>() else {
        return false;
    };
    uri.scheme_str() == Some("http")
        && matches!(uri.host(), Some("127.0.0.1" | "localhost" | "[::1]"))
}

fn matches(bytes: &[u8], sha256: &str) -> bool {
    let found: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    found.eq_ignore_ascii_case(sha256)
}

fn get(url: &str, limit: u64, time: Duration) -> Result<Vec<u8>, String> {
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
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_with_config()
        .limit(limit)
        .reader()
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Cannot read {url}: {error}"))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn a_program_that_does_not_work_leaves_the_old_one() {
        let folder = Store::for_test("put-program").0;
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("tool");
        put_program(&path, b"old", |_| Ok(())).unwrap();
        assert!(put_program(&path, b"new", |_| Err("no".into())).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        put_program(&path, b"new", |new| {
            assert_eq!(fs::read(new).unwrap(), b"new");
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert!(put_program(&folder.join("no/tool"), b"new", |_| Ok(())).is_err());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn checksums_ignore_capitals() {
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(matches(b"abc", sum) && matches(b"abc", &sum.to_uppercase()));
        assert!(!matches(b"abd", sum));
    }
}
