//! Says what kind of hash something is, and looks for its text in a word list.

use std::fs::File;
use std::io::{BufRead, BufReader};

use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha224, Sha256, Sha384, Sha512};

use krampus_kit::tool::{Answers, Question, Tool};

pub const TOOL: Tool = Tool {
    category: "encryption",
    name: "hash",
    about: "Identify a hash and test it against a word list",
    version: env!("CARGO_PKG_VERSION"),
    questions: &[
        Question::required("hash", "Which hash?"),
        Question::optional("wordlist", "Word list file? (empty to only identify it)"),
    ],
    run,
};

fn run(answers: &Answers) -> Result<(), String> {
    let hash = answers.get("hash").ok_or("Enter a hash.")?;
    let kind = identify(hash).ok_or("This does not look like a hash krampus knows.")?;
    println!("Type   {}", kind.name());

    let Some(path) = answers.path("wordlist") else {
        return Ok(());
    };
    let Kind::Plain(_, digest) = kind else {
        return Err("Krampus can only test MD5, SHA-1 and SHA-2 hashes.".into());
    };
    let target = from_hex(hash).ok_or("This is not a valid hash.")?;
    let file =
        File::open(&path).map_err(|error| format!("Cannot open {}: {error}", path.display()))?;
    let (word, tested) = search(BufReader::new(file), &target, digest)
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    match word {
        Some(word) => println!("Match  {}", printable(&word)),
        None => println!("Match  none in {tested} words"),
    }
    Ok(())
}

type DigestFn = fn(&[u8]) -> Vec<u8>;

enum Kind {
    /// The same text always gives the same hash, so words can be tested quickly.
    Plain(&'static str, DigestFn),
    /// Salted and slow on purpose. Krampus only names these.
    Password(&'static str),
}

impl Kind {
    fn name(&self) -> &'static str {
        match self {
            Kind::Plain(name, _) | Kind::Password(name) => name,
        }
    }
}

fn digest<D: Digest>(text: &[u8]) -> Vec<u8> {
    D::digest(text).to_vec()
}

fn identify(hash: &str) -> Option<Kind> {
    const PREFIXES: [(&str, &str); 9] = [
        ("$2a$", "bcrypt"),
        ("$2b$", "bcrypt"),
        ("$2y$", "bcrypt"),
        ("$argon2", "Argon2"),
        ("$scrypt$", "scrypt"),
        ("$y$", "yescrypt"),
        ("$6$", "SHA-512 crypt"),
        ("$5$", "SHA-256 crypt"),
        ("$1$", "MD5 crypt"),
    ];
    if let Some((_, name)) = PREFIXES.iter().find(|(start, _)| hash.starts_with(start)) {
        return Some(Kind::Password(name));
    }
    match from_hex(hash)?.len() {
        16 => Some(Kind::Plain(
            "MD5 (or NTLM, which looks the same)",
            digest::<Md5>,
        )),
        20 => Some(Kind::Plain("SHA-1", digest::<Sha1>)),
        28 => Some(Kind::Plain("SHA-224", digest::<Sha224>)),
        32 => Some(Kind::Plain("SHA-256", digest::<Sha256>)),
        48 => Some(Kind::Plain("SHA-384", digest::<Sha384>)),
        64 => Some(Kind::Plain("SHA-512", digest::<Sha512>)),
        _ => None,
    }
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = text
        .chars()
        .map(|c| c.to_digit(16).map(|digit| digit as u8))
        .collect::<Option<_>>()?;
    digits.len().is_multiple_of(2).then(|| {
        digits
            .chunks(2)
            .map(|pair| pair[0] << 4 | pair[1])
            .collect()
    })
}

/// The first matching word, and how many were tested. Word lists are often not UTF-8, so
/// lines are read as bytes.
fn search(
    mut words: impl BufRead,
    target: &[u8],
    digest: DigestFn,
) -> std::io::Result<(Option<String>, usize)> {
    let mut line = Vec::new();
    let mut tested = 0;
    while words.read_until(b'\n', &mut line)? > 0 {
        let word = line.strip_suffix(b"\n").unwrap_or(&line);
        let word = word.strip_suffix(b"\r").unwrap_or(word);
        tested += 1;
        if digest(word) == target {
            return Ok((Some(String::from_utf8_lossy(word).into_owned()), tested));
        }
        line.clear();
    }
    Ok((None, tested))
}

/// A word list can hold anything. Control characters are shown as text, so they cannot change
/// the terminal.
fn printable(word: &str) -> String {
    let mut shown = String::new();
    for c in word.chars() {
        if c.is_control() {
            shown.extend(c.escape_default());
        } else {
            shown.push(c);
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    // Published values for the text "abc".
    const MD5: &str = "900150983cd24fb0d6963f7d28e17f72";
    const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
    const SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn find(hash: &str, words: &[u8]) -> (Option<String>, usize) {
        let Some(Kind::Plain(_, digest)) = identify(hash) else {
            panic!("not a plain hash");
        };
        search(words, &from_hex(hash).unwrap(), digest).unwrap()
    }

    #[test]
    fn identifies_hashes() {
        let name = |hash| identify(hash).map(|kind| kind.name());
        assert!(name(MD5).unwrap().starts_with("MD5"));
        assert_eq!(name(SHA1), Some("SHA-1"));
        assert_eq!(name(SHA256), Some("SHA-256"));
        assert_eq!(name("$2b$12$abcdefghijklmnopqrstuv"), Some("bcrypt"));
        assert_eq!(name("hello"), None);
        assert_eq!(name("abc"), None);
        assert_eq!(name("é"), None);
    }

    #[test]
    fn finds_the_word() {
        for hash in [MD5, SHA1, SHA256, &SHA256.to_uppercase()] {
            assert_eq!(find(hash, b"one\nabc\ntwo\n"), (Some("abc".into()), 2));
        }
    }

    #[test]
    fn reads_windows_lines_other_encodings_and_a_last_line_without_a_break() {
        assert_eq!(find(MD5, b"caf\xe9\r\nabc\r\n").0, Some("abc".into()));
        assert_eq!(find(MD5, b"one\nabc").0, Some("abc".into()));
    }

    #[test]
    fn says_how_many_words_it_tested() {
        assert_eq!(find(MD5, b"one\ntwo\n"), (None, 2));
        assert_eq!(find(MD5, b""), (None, 0));
    }

    #[test]
    fn shows_control_characters_as_text() {
        assert_eq!(printable(r"café \o/"), r"café \o/");
        assert_eq!(printable("\x1b[2Ja\rb\u{9b}"), r"\u{1b}[2Ja\rb\u{9b}");
    }
}
