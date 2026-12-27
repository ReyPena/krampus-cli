//! Encrypts a file with a password, or decrypts one, in the standard age format.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};

use age::secrecy::SecretString;
use age::{DecryptError, Decryptor, Encryptor, scrypt};

use crate::ask;
use crate::tool::{Answers, Question, Tool};

pub const TOOL: Tool = Tool {
    category: "encryption",
    name: "lock",
    about: "Encrypt or decrypt a file with a password",
    questions: &[Question::required(
        "file",
        "Which file? (a locked one is unlocked)",
    )],
    run,
};

/// How every age file starts.
const HEADER: &[u8] = b"age-encryption.org/v1\n";

fn run(answers: &Answers) -> Result<(), String> {
    let path = answers.path("file").ok_or("Enter a file.")?;
    let cannot_read = |error| format!("Cannot read {}: {error}", path.display());
    if fs::metadata(&path).map_err(cannot_read)?.is_dir() {
        return Err("This is a folder. Krampus locks one file at a time.".into());
    }
    let mut input = File::open(&path).map_err(cannot_read)?;
    let locked = is_locked(&mut input).map_err(cannot_read)?;

    let output = output_path(&path, locked);
    if output.exists() {
        return Err(already_exists(&output));
    }
    let password = SecretString::from(ask::password(!locked)?);
    write_new(&output, |file| {
        if locked {
            unlock(input, file, password)
        } else {
            lock(input, file, scrypt::Recipient::new(password)).map_err(|error| error.to_string())
        }
    })?;

    let done = if locked { "Unlocked" } else { "Locked" };
    println!("{done}  {}", output.display());
    println!("The original file is still there.");
    Ok(())
}

fn is_locked(file: &mut File) -> io::Result<bool> {
    let mut start = Vec::new();
    file.take(HEADER.len() as u64).read_to_end(&mut start)?;
    file.rewind()?;
    Ok(start == HEADER)
}

/// `a.txt` becomes `a.txt.age` and back. A locked file with another name gets `.unlocked`.
fn output_path(path: &Path, locked: bool) -> PathBuf {
    if locked && path.extension().is_some_and(|end| end == "age") {
        return path.with_extension("");
    }
    let mut name = path.as_os_str().to_owned();
    name.push(if locked { ".unlocked" } else { ".age" });
    name.into()
}

fn already_exists(path: &Path) -> String {
    format!(
        "{} already exists. Move or rename it first.",
        path.display()
    )
}

/// Writes a new file, on Mac and Linux one only its owner can read. Never overwrites, and leaves nothing half done.
fn write_new(
    path: &Path,
    write: impl FnOnce(&mut File) -> Result<(), String>,
) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);

    let mut file = options.open(path).map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => already_exists(path),
        _ => format!("Cannot write {}: {error}", path.display()),
    })?;
    let result = write(&mut file).and_then(|()| file.sync_all().map_err(|e| e.to_string()));
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

fn lock(
    mut input: impl Read,
    output: impl Write,
    recipient: scrypt::Recipient,
) -> Result<(), Box<dyn std::error::Error>> {
    let recipients = std::iter::once(&recipient as &dyn age::Recipient);
    let mut writer = Encryptor::with_recipients(recipients)?.wrap_output(output)?;
    io::copy(&mut input, &mut writer)?;
    writer.finish()?;
    Ok(())
}

fn unlock(input: impl Read, mut output: impl Write, password: SecretString) -> Result<(), String> {
    let damaged = |error| format!("This file is damaged: {error}");
    let decryptor = Decryptor::new(input).map_err(|error| error.to_string())?;
    if !decryptor.is_scrypt() {
        return Err("This file was locked with a key, not a password.".into());
    }
    let identity = scrypt::Identity::new(password);
    let mut reader = decryptor
        .decrypt(std::iter::once(&identity as &dyn age::Identity))
        .map_err(|error| match error {
            DecryptError::DecryptionFailed | DecryptError::NoMatchingKeys => {
                "Wrong password.".into()
            }
            error => error.to_string(),
        })?;
    io::copy(&mut reader, &mut output).map_err(damaged)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Locks quickly. Real files use a much slower setting.
    fn locked(text: &[u8], password: &str) -> Vec<u8> {
        let mut recipient = scrypt::Recipient::new(password.to_string().into());
        recipient.set_work_factor(2);
        let mut output = Vec::new();
        lock(text, &mut output, recipient).unwrap();
        output
    }

    fn unlocked(file: &[u8], password: &str) -> Result<Vec<u8>, String> {
        let mut output = Vec::new();
        unlock(file, &mut output, password.to_string().into()).map(|()| output)
    }

    #[test]
    fn gives_back_the_same_bytes() {
        let big: Vec<u8> = (0..200_000u32).map(|n| n as u8).collect();
        for text in [&b""[..], b"hello", &big] {
            let file = locked(text, "goat");
            assert!(file.starts_with(HEADER));
            assert_eq!(unlocked(&file, "goat").unwrap(), text);
        }
    }

    #[test]
    fn refuses_a_wrong_password() {
        let file = locked(b"hello", "goat");
        assert_eq!(unlocked(&file, "sheep"), Err("Wrong password.".into()));
    }

    #[test]
    fn notices_damage() {
        let mut changed = locked(b"hello", "goat");
        *changed.last_mut().unwrap() ^= 1;
        assert!(unlocked(&changed, "goat").is_err());

        let big = locked(&[7; 200_000], "goat");
        assert!(unlocked(&big[..100_000], "goat").is_err());
    }

    #[test]
    fn names_the_new_file() {
        let name = |path, locked| output_path(Path::new(path), locked);
        assert_eq!(name("a/b.txt", false), Path::new("a/b.txt.age"));
        assert_eq!(name("a/b.txt.age", true), Path::new("a/b.txt"));
        assert_eq!(name("a/b", true), Path::new("a/b.unlocked"));
    }

    #[test]
    fn never_overwrites_and_cleans_up_after_a_failure() {
        let folder = std::env::temp_dir().join(format!("krampus-test-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("file");

        assert!(write_new(&path, |_| Err("stop".into())).is_err());
        assert!(!path.exists());

        fs::write(&path, "mine").unwrap();
        assert!(write_new(&path, |_| Ok(())).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"mine");
        fs::remove_dir_all(&folder).unwrap();
    }
}
