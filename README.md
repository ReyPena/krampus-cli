# Krampus

Krampus puts everyday security checks in one terminal menu. Find open ports, see the devices on your
network, identify a hash, or lock a file with a password. Pick a tool, answer its questions, and read the
result. Written in Rust.

**Website: [reypena.github.io/krampus-cli](https://reypena.github.io/krampus-cli/)**

![The krampus menu: a horned goat skull in red, the legal warning, and the list of tools](docs/screenshot.png)

> [!WARNING]
> **For legal use only.** Krampus is meant to be used according to the law. Test only what you own or
> have clear permission to test. The author is not responsible for misuse or damage caused by this tool,
> or for what bad actors do with it.

Krampus is at an early stage. Six tools work today: four are built in, and two are modules you can add.
The full list is under [Plugins](#plugins).

## Install

A ready-made program is published for macOS and Linux. The commands below get the latest
[release](https://github.com/ReyPena/krampus-cli/releases/latest). On Windows, krampus runs too, but
there is no ready-made download yet, so [build it from source](#run-it-locally).

**macOS** (Apple and Intel)

```sh
curl -L https://github.com/ReyPena/krampus-cli/releases/latest/download/krampus-macos.tar.gz | tar xz krampus
./krampus
```

**Linux** (x86-64)

```sh
curl -L https://github.com/ReyPena/krampus-cli/releases/latest/download/krampus-linux.tar.gz | tar xz krampus
./krampus
```

To run it from any folder, move `krampus` to a folder in your `PATH`, such as `/usr/local/bin`.

The program is not signed. If you download it with a browser, macOS may block it the first
time, so use the commands above or build it yourself.

## Run it locally

You need [Rust](https://www.rust-lang.org/tools/install) 1.89 or newer.

```sh
git clone https://github.com/ReyPena/krampus-cli
cd krampus-cli
cargo run                          # open the menu
cargo run -- ports 127.0.0.1       # run one tool
cargo test                         # run the tests
cargo install --path .             # install it as "krampus"
```

### Build one file and run it

Krampus is a single program with everything inside, so nothing has to be installed:

```sh
cargo build --release
./target/release/krampus           # on Windows: .\target\release\krampus.exe
```

You can copy that file anywhere, such as a USB stick, and run it on another computer with the same system
and processor. That computer does not need Rust. To remove krampus, delete the file.

## Use it

In the menu, type to filter, move with the arrows, choose with enter, and go back with esc.

Every tool also runs without the menu:

```sh
krampus ports 192.168.1.10                 # the 40 most common ports
krampus ports 192.168.1.10 22,80,8000-8100
krampus hosts
krampus hash 5d41402abc4b2a76b9719d911017c592 words.txt
krampus lock notes.txt                     # makes notes.txt.age
krampus lock notes.txt.age                 # makes notes.txt again
krampus ports --help
```

None of them needs root or an administrator.

- **ports** asks if you have permission before it tests anything outside a private network.
- **hosts** looks at your own network, up to 254 addresses. On a Mac, a terminal other than Apple's
  may first need permission in System Settings, Privacy & Security, Local Network.
- **lock** uses the standard [age](https://age-encryption.org) format, so other age programs can open
  the files. It never overwrites or deletes a file, so the original stays until you remove it. There is
  no way to recover a forgotten password.

## Use it with an AI

[`skills/krampus/SKILL.md`](skills/krampus/SKILL.md) teaches an AI agent how to use krampus and how to create
a plugin for it. Codex, Copilot CLI and Gemini CLI read skills from `~/.agents/skills`:

```sh
mkdir -p ~/.agents/skills/krampus
cd ~/.agents/skills/krampus
curl -LO https://raw.githubusercontent.com/ReyPena/krampus-cli/main/skills/krampus/SKILL.md
curl -LO https://raw.githubusercontent.com/ReyPena/krampus-cli/main/skills/krampus/creating-plugins.md
curl -LO https://raw.githubusercontent.com/ReyPena/krampus-cli/main/skills/krampus/official-plugins.md
```

For Claude Code, use `~/.claude/skills` instead. With any other AI, give it the text of those files.

The AI can run what is safe on its own. Permission to test a public address and passwords stay with you: krampus
asks for them in your terminal.

## Updates

While the menu is open, krampus asks GitHub once a day if there is a newer version, and sends nothing about
you. A newer one shows up in the menu, and you decide when to get it:

```sh
krampus update
```

The download is checked and tried before it replaces the old program. In the menu, under Manage modules and
then Update settings, you can turn on updating without asking, or turn the check off. `KRAMPUS_NO_CHECK=1`
turns it off too.

## Plugins

Every tool that is ready is an official module. Four also come built into krampus, so they work right away and
without internet. Get the others from the menu, under Manage modules, or with:

```sh
krampus modules add official
krampus modules install headers
```

| Category | Plugin | What it does | Status |
|---|---|---|---|
| encryption | `hash` | Identify a hash and test it against a word list | Official module, also built in |
| encryption | `lock` | Encrypt or decrypt a file with a password | Official module, also built in |
| network | `ports` | Find open ports on a machine | Official module, also built in |
| network | `hosts` | Find devices on your network | Official module, also built in |
| network | `dns` | Look up the DNS records of a domain | Official module |
| network | `whois` | Show who registered a domain or address | Planned |
| network | `trace` | Show the route to a machine | Planned |
| network | `banner` | Read the name and version a service announces | Planned |
| wifi | `scan` | List nearby networks, their channel and signal | Planned |
| wifi | `audit` | Point out nearby networks with weak or no security | Planned |
| web | `cert` | Check a site's certificate and TLS versions | Planned |
| web | `headers` | Check a site's security headers | Official module |
| web | `paths` | Look for pages and files left exposed on a site | Planned |
| encryption | `encode` | Encode or decode base64, hex and URLs | Planned |
| encryption | `jwt` | Read a JSON Web Token and point out weak settings | Planned |
| encryption | `password` | Make a strong password, or rate one | Planned |
| files | `secrets` | Find passwords and keys left in a folder | Planned |
| files | `metadata` | Show the hidden details in a photo or document | Planned |
| system | `listening` | Show which programs accept connections on this computer | Planned |
| system | `ssh` | Check an SSH configuration for weak settings | Planned |

## Add a plugin

Each official plugin is one folder in `modules`: a name, some questions and a function. The menu, the
command and its help are built from it. **[Read the guide](https://reypena.github.io/krampus-cli/write.html)** to write your first one.

You can also keep tools in a repo of your own, and add them to krampus with its address. See
**[the plugin system](https://reypena.github.io/krampus-cli/modules.html)**.

Every plugin comes with tests. GitHub runs them on macOS and Linux for each change, and keeps a
program for each system with the run, so any change can be tried before it is released.
