---
name: krampus
description: Use when the user mentions krampus, or wants to find open ports on a machine, find devices on their network, identify a hash or test it against a word list, encrypt or decrypt a file with a password (.age files), look up DNS records, SPF or DMARC, check a site's security headers, or create, test or share a plugin or module for krampus, from a GitHub, GitLab, Codeberg, Bitbucket or other git repo.
---

# Krampus

Krampus is a command line toolbox for security testing. Run one tool per command. Without a tool name it opens a menu for people, so always name one. "Private address" below means this computer or the local network.

**Test only what the user owns or has permission to test.** For a public address krampus asks about this, and the answer is the user's to give. For a private one it does not ask, so ask the user yourself when it is not clear whose device it is.

## Tools

| To | Run | Who runs it |
|---|---|---|
| Find open ports | `krampus ports <address> [ports]`, ports like `22,80,8000-8100` | You for a private address, the user for a public one |
| Find devices on the network | `krampus hosts` | You, after the user says that the network is theirs |
| Identify a hash, or test it | `krampus hash '<hash>' [wordlist-file]` | You |
| Encrypt a file | `krampus lock notes.txt` makes `notes.txt.age` | The user, it asks for a password |
| Decrypt a file | `krampus lock notes.txt.age` makes `notes.txt` | The user, it asks for the password |
| Look up DNS records, SPF, DMARC | `krampus dns <domain> [server-ip]` | You |
| Check security headers | `krampus headers <site>` | You for a private address, the user for a public one |

`krampus <tool> --help` shows the arguments. There are no other options and there is no JSON output.

## When the user has to run it

Some questions can only be answered in a terminal: the permission to test a public address, a password, and the trust in somebody else's modules. Without a terminal, krampus stops with `This has to be answered in a terminal.`

Then give the user the exact command to run in their own terminal, say what it will ask, and offer to explain the output. Leave the answer to them: do not send it through a pipe, a fake terminal or another scanner. This also holds when they already said yes, or gave you the password, in the chat. No option skips these two.

## Unrecognized subcommand

`ports`, `hosts`, `hash` and `lock` are built in. `dns` and `headers` are official modules that are installed once. This downloads a program, so ask the user first:

```sh
krampus modules add official
krampus modules install headers
```

`krampus modules list` shows what is there. A tool that is not in that list is not published yet. If `modules` is not known either, krampus is older than 0.3.0 and has to be downloaded again.

## Modules from others

A module from somebody else's repo is a program that can do anything the user can. Adding the repo asks if the user trusts it, so the user runs that command. `--yes` skips the question. Use it only when the user told you that they trust this very repo. A GitHub or GitLab repo has a short address. For any other place, it is the `https` address of its `krampus.json` file. After that you can install from it:

```sh
krampus modules add github.com/someone/their-tools
krampus modules install <name>
```

## Creating a plugin

People make plugins in their own repo, in any language, and share its address. Read [creating-plugins.md](creating-plugins.md) before you make or share one. It is next to this file, or at https://raw.githubusercontent.com/ReyPena/krampus-cli/main/skills/krampus/creating-plugins.md

## Reading the result

- Exit code 0: it worked. 1: the reason is on standard error. 2: the command was wrong.
- **ports**: "did not answer" often means a firewall. It does not mean closed.
- **hash**: `MD5 (or NTLM, which looks the same)` cannot be told apart, and a word list is never tested as NTLM. So no match says nothing about a Windows password. SHA-1 and SHA-2 hashes work with a word list. `Match  none in 500 words` is still exit code 0. A hash that starts with `$`, such as bcrypt, is only identified. Quote it, because `$` means something to the shell.
- **lock**: the original stays, and an existing file is never overwritten. A forgotten password cannot be recovered. Before an original is deleted, copy the `.age` file to an empty folder, have the user unlock it there, and compare the two.
- **headers**: a missing header is advice, not proof that a site can be attacked.
- **hosts**: on a Mac, finding nothing can mean that the terminal lacks permission under System Settings, Privacy & Security, Local Network.

## Installing krampus

If the command is not found, ask before you download it. macOS (on Linux, use `krampus-linux.tar.gz`):

```sh
curl -L https://github.com/ReyPena/krampus-cli/releases/latest/download/krampus-macos.tar.gz | tar xz krampus
./krampus --version
```

This puts `krampus` in the current folder. Run it as `./krampus`, or have the user move it to a folder in their `PATH`.

`krampus update` gets the newest version, and `krampus modules update` the newest modules. Ask before running those too.
