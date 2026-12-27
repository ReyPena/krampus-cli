# Krampus

A small terminal toolbox for security testing, written in Rust. One list: pick a tool, answer its
questions, read the result.

![The krampus menu: a horned goat skull in red, the legal warning, and the list of tools](docs/screenshot.png)

> [!WARNING]
> **For legal use only.** Krampus is meant to be used according to the law. Test only what you own or
> have clear permission to test. The author is not responsible for misuse or damage caused by this tool,
> or for what bad actors do with it.

Krampus is at an early stage. One tool works today, and the rest are listed under [Plugins](#plugins).

## Run it

You need [Rust](https://www.rust-lang.org/tools/install) 1.88 or newer, on macOS or Linux.

```sh
cargo install --git https://github.com/ReyPena/krampus-cli
krampus
```

In the menu, type to filter, move with the arrows, choose with enter, and go back with esc.

Every tool also runs without the menu:

```sh
krampus hash 5d41402abc4b2a76b9719d911017c592
krampus hash 5d41402abc4b2a76b9719d911017c592 words.txt
krampus hash --help
```

## Plugins

| Category | Plugin | What it does | Status |
|---|---|---|---|
| encryption | `hash` | Identify a hash and test it against a word list | Ready |
| encryption | `lock` | Encrypt or decrypt a file with a password | Next |
| network | `ports` | Find open ports on a machine | Next |
| network | `hosts` | Find devices on your network | Next |
| network | `dns` | Look up the DNS records of a domain | Planned |
| network | `whois` | Show who registered a domain or address | Planned |
| network | `trace` | Show the route to a machine | Planned |
| network | `banner` | Read the name and version a service announces | Planned |
| wifi | `scan` | List nearby networks, their channel and signal | Planned |
| wifi | `audit` | Point out nearby networks with weak or no security | Planned |
| web | `cert` | Check a site's certificate and TLS versions | Planned |
| web | `headers` | Check a site's security headers | Planned |
| web | `paths` | Look for pages and files left exposed on a site | Planned |
| encryption | `encode` | Encode or decode base64, hex and URLs | Planned |
| encryption | `jwt` | Read a JSON Web Token and point out weak settings | Planned |
| encryption | `password` | Make a strong password, or rate one | Planned |
| files | `secrets` | Find passwords and keys left in a folder | Planned |
| files | `metadata` | Show the hidden details in a photo or document | Planned |
| system | `listening` | Show which programs accept connections on this computer | Planned |
| system | `ssh` | Check an SSH configuration for weak settings | Planned |

## Add a plugin

Plugins are built into the program. Each one is a single file in its category's folder, such as
[`src/tools/encryption/hash.rs`](src/tools/encryption/hash.rs):

```rust
pub const TOOL: Tool = Tool {
    category: "encryption",
    name: "hash",
    about: "Identify a hash and test it against a word list",
    questions: &[
        Question::required("hash", "Which hash?"),
        Question::optional("wordlist", "Word list file? (empty to only identify it)"),
    ],
    run,
};
```

Then add it to the list in [`src/tools/mod.rs`](src/tools/mod.rs). The menu, the command and its help are
built from that. Run `cargo test` before you commit.
