# Krampus-cli

An early experiment from 2023: the start of an extendable command line tool, written
in Rust. It is a skeleton, not a finished tool.

The only command, `interactive`, prints a header (a title, plus a small PNG turned into
ASCII art and centered to the terminal width) and a welcome message, then exits. There is
no menu yet, and the AWS module is an empty file.

![The krampus interactive command, showing the title banner and ASCII art](docs/screenshot.png)

```
$ krampus --help
Utility extendable cli

Usage: krampus [COMMAND]

Commands:
  interactive  Run in interactive mode [aliases: i]
  help         Print this message or the help of the given subcommand(s)
```

## Run it

You need a current stable [Rust](https://www.rust-lang.org/tools/install) toolchain
(1.88 or newer).

```sh
cargo run -- interactive
cargo test
```

Built with [clap](https://docs.rs/clap), [image](https://docs.rs/image) and
[terminal_size](https://docs.rs/terminal_size).

The repository also contains the `.zshrc` and `.wezterm.lua` config files the author was
using on Linux in 2024. The tool does not use them.
