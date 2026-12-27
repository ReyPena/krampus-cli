//! Encrypts a file with a password, or decrypts one, in the standard age format.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};

use age::secrecy::SecretString;
use age::{DecryptError, Decryptor, Encryptor, scrypt};

use krampus_kit::ask;
use krampus_kit::tool::{Answers, Question, Tool};

pub const TOOL: Tool = Tool {
    category: "encryption",
    name: "lock",
    about: "Encrypt or decrypt a file with a password",
    version: env!("CARGO_PKG_VERSION"),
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
    let (done, output) = convert(&path, ask::password)?;
    println!("{done}  {}", output.display());
    println!("The original file is still there.");
    Ok(())
}

/// Locks or unlocks a file into a new one. `password` is told whether it is for a new lock.
fn convert(
    path: &Path,
    password: impl FnOnce(bool) -> Result<String, String>,
) -> Result<(&'static str, PathBuf), String> {
    let cannot_read = |error| format!("Cannot read {}: {error}", path.display());
    if fs::metadata(path).map_err(cannot_read)?.is_dir() {
        return Err("This is a folder. Krampus locks one file at a time.".into());
    }
    let mut input = File::open(path).map_err(cannot_read)?;
    let locked = is_locked(&mut input).map_err(cannot_read)?;

    let output = output_path(path, locked);
    if output.exists() {
        return Err(already_exists(&output));
    }
    let password = SecretString::from(password(!locked)?);
    // Trying a password is slow on purpose. Stopping with ctrl-c during that leaves no new file.
    if locked {
        let mut reader = unlock(input, password)?;
        write_new(&output, |file| {
            io::copy(&mut reader, file).map(drop).map_err(damaged)
        })?;
        Ok(("Unlocked", output))
    } else {
        let encryptor = encryptor(&scrypt::Recipient::new(password))?;
        write_new(&output, |file| {
            lock(input, file, encryptor).map_err(|error| error.to_string())
        })?;
        Ok(("Locked", output))
    }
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

/// The file that is being written.
static HALF_DONE: Mutex<Option<PathBuf>> = Mutex::new(None);

fn half_done() -> MutexGuard<'static, Option<PathBuf>> {
    HALF_DONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Removes a half done file when the program is stopped, with ctrl-c or by closing the terminal.
fn clean_up_when_stopped() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // Without this, locking still works.
        let _ = ctrlc::set_handler(|| {
            let mut path = half_done();
            if let Some(path) = path.take() {
                let _ = fs::remove_file(path);
            }
            std::process::exit(130);
        });
    });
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

    clean_up_when_stopped();
    // Held until the file is there, so that a file of somebody else is never removed.
    let mut current = half_done();
    let mut file = options.open(path).map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => already_exists(path),
        _ => format!("Cannot write {}: {error}", path.display()),
    })?;
    *current = Some(path.to_path_buf());
    drop(current);
    let result = write(&mut file).and_then(|()| file.sync_all().map_err(|e| e.to_string()));
    drop(file);
    let mut current = half_done();
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    *current = None;
    result
}

fn encryptor(recipient: &scrypt::Recipient) -> Result<Encryptor, String> {
    Encryptor::with_recipients(std::iter::once(recipient as &dyn age::Recipient))
        .map_err(|error| error.to_string())
}

fn lock(mut input: impl Read, output: impl Write, encryptor: Encryptor) -> io::Result<()> {
    let mut writer = encryptor.wrap_output(output)?;
    io::copy(&mut input, &mut writer)?;
    writer.finish()?;
    Ok(())
}

/// Checks the password, and gives what is inside.
fn unlock(input: impl Read, password: SecretString) -> Result<impl Read, String> {
    let decryptor = Decryptor::new(input).map_err(|error| error.to_string())?;
    if !decryptor.is_scrypt() {
        return Err("This file was locked with a key, not a password.".into());
    }
    let identity = scrypt::Identity::new(password);
    decryptor
        .decrypt(std::iter::once(&identity as &dyn age::Identity))
        .map_err(|error| match error {
            DecryptError::DecryptionFailed | DecryptError::NoMatchingKeys => {
                "Wrong password.".into()
            }
            error => error.to_string(),
        })
}

fn damaged(error: io::Error) -> String {
    format!("This file is damaged: {error}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Locks quickly. Real files use a much slower setting.
    fn locked(text: &[u8], password: &str) -> Vec<u8> {
        let mut recipient = scrypt::Recipient::new(password.to_string().into());
        recipient.set_work_factor(2);
        let mut output = Vec::new();
        lock(text, &mut output, encryptor(&recipient).unwrap()).unwrap();
        output
    }

    fn unlocked(file: &[u8], password: &str) -> Result<Vec<u8>, String> {
        let mut output = Vec::new();
        let mut reader = unlock(file, password.to_string().into())?;
        reader.read_to_end(&mut output).map_err(damaged)?;
        Ok(output)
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

    /// An empty folder for one test, removed at the end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(test: &str) -> Self {
            let name = format!("krampus-{test}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn never_overwrites_and_cleans_up_after_a_failure() {
        let folder = Folder::new("write");
        let path = folder.0.join("file");

        assert!(write_new(&path, |_| Err("stop".into())).is_err());
        assert!(!path.exists());

        fs::write(&path, "mine").unwrap();
        assert!(write_new(&path, |_| Ok(())).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"mine");
    }

    #[test]
    fn locks_and_unlocks_a_file() {
        let folder = Folder::new("convert");
        let note = folder.0.join("note.txt");
        let locked = folder.0.join("note.txt.age");
        fs::write(&note, "hello").unwrap();

        let result = convert(&note, |new| {
            assert!(new, "a new password is asked for twice");
            Ok("goat".into())
        });
        assert_eq!(result, Ok(("Locked", locked.clone())));
        assert_eq!(fs::read(&note).unwrap(), b"hello", "the original stays");

        let refused = convert(&note, |_| panic!("asked before looking for the new file"));
        assert!(refused.unwrap_err().contains("already exists"));

        fs::remove_file(&note).unwrap();
        let wrong = convert(&locked, |_| Ok("sheep".into()));
        assert_eq!(wrong, Err("Wrong password.".into()));
        assert!(!note.exists());

        let result = convert(&locked, |new| {
            assert!(!new);
            Ok("goat".into())
        });
        assert_eq!(result, Ok(("Unlocked", note.clone())));
        assert_eq!(fs::read(&note).unwrap(), b"hello");
    }

    #[test]
    fn refuses_folders_and_missing_files() {
        let folder = Folder::new("refuse");
        let never = |_| panic!("asked for a password");
        assert!(convert(&folder.0, never).unwrap_err().contains("folder"));
        let missing = folder.0.join("missing");
        assert!(
            convert(&missing, never)
                .unwrap_err()
                .contains("Cannot read")
        );
    }

    /// Runs itself again as a program that never stops writing, and stops that with ctrl-c.
    #[cfg(unix)]
    #[test]
    fn ctrl_c_leaves_nothing_half_done() {
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};

        const FILE: &str = "KRAMPUS_TEST_HALF_DONE";
        if let Some(path) = std::env::var_os(FILE) {
            let start = Instant::now();
            let _ = write_new(Path::new(&path), |file| {
                while start.elapsed() < Duration::from_secs(20) {
                    file.write_all(b"half").unwrap();
                    std::thread::sleep(Duration::from_millis(1));
                }
                Ok(())
            });
            return;
        }

        let path = std::env::temp_dir().join(format!("krampus-half-{}", std::process::id()));
        let mut program = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::ctrl_c_leaves_nothing_half_done"])
            .env(FILE, &path)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while fs::metadata(&path).map_or(0, |file| file.len()) == 0 {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "nothing was written"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let id = program.id().to_string();
        assert!(
            Command::new("kill")
                .args(["-INT", &id])
                .status()
                .unwrap()
                .success()
        );
        let status = program.wait().unwrap();
        let left = path.exists();
        let _ = fs::remove_file(&path);
        assert!(!left, "a half done file is left");
        assert_eq!(status.code(), Some(130));
    }
}
