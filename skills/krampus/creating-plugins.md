# Creating a krampus plugin

There are two kinds. When the user did not say which, use the first.

- **Module**: a program in any language, offered from the user's own repo. Nobody has to accept it.
- **Official plugin**: Rust code in the krampus repo, sent as a pull request.

"Plugin" and "tool" mean either one. Both ask a few questions, do one thing and print the result. Plugins help people test what they own or have permission to test. Do not make one that attacks, spies on or blocks other people.

## Module

### 1. The program

- Its answers come as JSON on standard input: `{"answers":{"file":"notes.txt","limit":"3"}}`. Every value is text. An optional question that was left empty is not in it.
- Print the result as plain text for a person. Krampus shows it as it is.
- Exit code 0 when it worked, also when the result is bad news for the user. When it could not do its job, print to standard error what to do about it, and exit with 1.
- Text from a file or a server can hold control codes. Show it as plain characters.
- Krampus starts the file directly. A script needs a first line such as `#!/usr/bin/env python3`, and works only where that program is installed. Krampus makes the download executable. Scripts do not work on Windows.

```python
#!/usr/bin/env python3
"""Counts the lines of a file."""
import json
import sys

answers = json.load(sys.stdin)["answers"]
try:
    with open(answers["file"], "rb") as file:
        print(f"{sum(1 for _ in file)} lines")
except OSError as error:
    sys.exit(f"Cannot read the file: {error.strerror}")  # exits with 1
```

### 2. The list

`krampus.json` goes at the top of the repo. One list can offer many modules.

```json
{
  "modules": [
    {
      "name": "lines",
      "category": "files",
      "about": "Count the lines of a file",
      "version": "0.1.0",
      "questions": [
        { "name": "file", "ask": "Which file?", "required": true }
      ],
      "binaries": {
        "macos-aarch64": { "url": "http://127.0.0.1:8000/lines.py", "sha256": "<64 hex digits>" },
        "linux-x86_64": { "url": "http://127.0.0.1:8000/lines.py", "sha256": "<64 hex digits>" }
      }
    }
  ]
}
```

- **name**, of the module and of each question: small letters, digits and dashes, starting with a letter, at most 32 characters. A question cannot be named `help`. A module cannot use the name of a tool that is there, or `modules` or `update`.
- **category**, **about** and **ask**: one line, at most 200 characters. The category can be a new one, or one that is there: `network`, `encryption` or `web`.
- **version**: three numbers, like `0.1.0`.
- **questions**: required ones first, and as few as possible. They are also the arguments of the command, in the same order.
- `"password": true` on a question hides what is typed. It has to be required too, and is never an argument. With a password question `key` and then an optional `limit`, the command is `krampus <name> [limit]`, and krampus asks for `key` in the terminal.
- `"needs_permission": true` on the module makes krampus ask if the user may test the target. Set it for everything that touches other machines.
- **binaries**: one entry for each system that it works on: `macos-aarch64`, `macos-x86_64`, `linux-x86_64`, `windows-x86_64`. A script can use the same file for several. Get the checksum with `shasum -a 256 <file>`, or `sha256sum <file>` on Linux.

### 3. Try it

First without krampus, also with a wrong answer. Use a made-up password if it asks for one:

```sh
echo '{"answers":{"file":"notes.txt"}}' | ./lines.py
```

Then in krampus. Serve the folder with `python3 -m http.server 8000 --bind 127.0.0.1`. Only a list on this computer may use `http`. Adding a source asks if the user trusts it. For the plugin that you just made for the user, on this computer, `--yes` answers that:

```sh
krampus modules add http://127.0.0.1:8000/krampus.json --yes
krampus modules install lines
krampus lines notes.txt
```

A module that asks for a password or for permission needs a terminal, so the user runs the last command.

When you are done, `krampus modules remove lines` takes the module away, and `krampus modules remove 127.0.0.1:8000/krampus.json` the source. Then stop the web server.

### 4. Share it

Publishing is public, so ask the user first.

1. Put the program in a release of the user's GitHub or GitLab repo.
2. Change each `url` to that download. It has to start with `https`.
3. Put `krampus.json` at the top of the repo. Others add it with `krampus modules add github.com/<owner>/<repo>`.

For a new version, publish the program at a new address, then change `version`, `url` and `sha256` together. Without a higher version, nobody gets it.

## Official plugin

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

- **Questions**: `Question::required(name, ask)` first, then `Question::optional(name, ask)`. The names follow the rules for a module.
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
