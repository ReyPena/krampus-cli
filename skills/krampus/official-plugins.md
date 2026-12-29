# Creating an official krampus plugin

This is for a tool that becomes part of krampus itself: Rust code in the krampus repo, sent as a pull request. For a plugin in the user's own repo, read [creating-plugins.md](creating-plugins.md) instead.

It needs Rust 1.89 or newer and a copy of `https://github.com/ReyPena/krampus-cli`. Make a folder `modules/<name>` with three files. Nothing else has to list it: the build finds every folder in `modules`, and the top `krampus.json` is written by GitHub, so leave that one alone. This is the whole plugin `hex`. Use your own name everywhere it says `hex`:

`modules/hex/Cargo.toml`

```toml
[package]
name = "krampus-hex"
version = "0.1.0"
edition.workspace = true
rust-version.workspace = true
repository.workspace = true
description = "Write text as hexadecimal"

[dependencies]
krampus-kit = { path = "../../kit" }
```

`modules/hex/src/main.rs`

```rust
krampus_kit::module!(krampus_hex::TOOL);
```

`modules/hex/src/lib.rs`

```rust
//! Writes text as hexadecimal.

use krampus_kit::tool::{Answers, Question, Tool};

pub const TOOL: Tool = Tool {
    category: "encryption",
    name: "hex",
    about: "Write text as hexadecimal",
    version: env!("CARGO_PKG_VERSION"),
    questions: &[Question::required("text", "Which text?")],
    run,
};

fn run(answers: &Answers) -> Result<(), String> {
    let text = answers.get("text").ok_or("Enter some text.")?;
    println!("{}", to_hex(text));
    Ok(())
}

fn to_hex(text: &str) -> String {
    text.bytes().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_two_digits_for_every_byte() {
        assert_eq!(to_hex("goat"), "676f6174");
        assert_eq!(to_hex(""), "");
    }
}
```

- **Questions**: `Question::required(name, ask)` first, then `Question::optional(name, ask)`. A name has small letters, digits and dashes, starts with a letter, has at most 32 characters, and is not `help`.
- **Answers**: `answers.get("text")` is `None` when it was left empty. Spaces around an answer are gone. `answers.path("file")` is a file path where `~/` works.
- **Problems**: return `Err` with a sentence that says how to fix it. Do not panic or exit.
- **Other machines**: call `krampus_kit::ask::permission(target)?` before anything is sent to an address where `krampus_kit::net::is_private(address)` is false. `krampus_kit::net::resolve(name)?` turns a name into an address.
- **Passwords**: `krampus_kit::ask::password(new)?`, never a question. `true` asks twice, for a new password.
- **Every system**: it has to work on Windows, macOS and Linux, without root. Use the standard library or a crate that supports all three before a system command.
- **Tests**: keep the work in small functions that return a value, and test those. A test may only connect to `127.0.0.1`. `modules/hash/tests/module.rs` shows how to test the whole program.

Try it, then run what GitHub runs:

```sh
echo '{"answers":{"text":"goat"}}' | cargo run -p krampus-hex
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
```

`krampus hex` does not exist yet at this point. The plugin becomes an official module with the next release after it is accepted.

Before the pull request, which needs the user's yes:

- Add it to the plugin table in `README.md` as `Official module`. If it is there as `Planned`, change that row, and keep a planned row for what it does not do yet.
- Add it to the tools in `skills/krampus/SKILL.md`, written like `` `krampus hex <text>` ``, or a test fails. Also add it to the description at the top and to the list of official modules.
- Commit the change of `Cargo.lock`.
- For a change to a plugin that is already there, raise the `version` in its `Cargo.toml`.
