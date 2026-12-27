# Krampus modules: prebuilt-binary plugins from a git index

Status: approved, all phases built, the official modules are not published yet
Date: 2026-12-27

## Intent and why

Today every krampus tool is compiled into the one binary. Adding a tool means
editing the source and shipping a new release. The goal of this work is to let
people **add tools from a URL without rebuilding krampus**, and to let the
project ship a growing set of "official modules" from one repo that users can
pull in and keep updated.

The shape comes straight from how other compiled command-line tools solve this
(`gh` extensions, `kubectl krew`): a tool is a **separate prebuilt program**,
listed in a **git-hosted index** that krampus reads, downloaded per OS with a
**checksum**, and run as a subprocess. Nothing is loaded into the running
binary — Rust has no stable way to do that safely, and no mainstream tool does.

## Goals

- Add a module **source** (an index) by URL, from inside the CLI.
- An index is a **monorepo**: one repo/manifest listing many modules. This is
  how "official modules" ship.
- Installed modules appear in the menu and on the command line exactly like
  built-in tools — same navigation, same question flow.
- Show **how many installed modules are behind** their latest version.
- **Update** modules on request; **auto-update** is an opt-in toggle, per
  source, **off by default**.
- Works on Windows, macOS and Linux, and needs **nothing installed** beyond
  krampus itself (no git, no Rust, no package manager).
- The four built-in tools (`ports`, `hosts`, `hash`, `lock`) **stay compiled
  in** — fast, offline, always present — and are never converted into modules.
- **Performance stays flat as modules pile up.** The menu opens instantly from
  local state no matter how many modules are installed, and nothing about
  modules — listing, update checks, or running one — blocks or slows the menu.
- **Great out of the box.** On first open the four built-in tools work with zero
  setup, no network, and no configuration. Modules are an invitation, never a
  requirement, and getting the official ones is one step.
- **Krampus keeps itself current.** It watches for the latest release of the CLI,
  says when there is a newer one, and can download that program and replace
  itself in one step.

## Non-goals

- Taking the four built-in tools (`ports`, `hosts`, `hash`, `lock`) out of krampus.
  They are modules too now, but stay compiled in: fast, offline, always present.
- A central public registry or ratings. A source is just a URL the user adds.
- Loading native plugin code into the krampus process (dynamic libraries).
- Sandboxing module execution. Modules run with the user's own privileges, the
  same as `gh`/`krew` extensions. (Noted as a possible future direction.)
- Running arbitrary code to *discover* a module. Browsing and listing never
  execute a module (see Security).

## Anti-goals (these would make it a failure)

- Silent, automatic execution of updated third-party code. Auto-update is off
  by default and clearly a per-source choice.
- Treating a manifest's contents as instructions (a manifest that "asks" to add
  another source, run something, or trust a key must be ignored — it is data).
- A download that runs without a checksum match.
- An update that leaves the user without a working krampus.

## Approaches considered

**A — Prebuilt-binary modules + an index (chosen).** Each module is a standalone
`krampus-<name>` program, built per OS/CPU, listed in an index manifest with a
download URL and sha256 per platform. krampus fetches the manifest over HTTPS,
downloads the matching binary, verifies the checksum, and runs it as a
subprocess. Matches `gh`/`krew`. Gives the full "download krampus and add
modules" experience with no toolchain. Cost: krampus runs fetched native code
for third-party modules — fenced with checksums, pinning, off-by-default
auto-update, and a visible "not reviewed" warning.

**B — Source modules + rebuild (rejected).** `module add <url>` clones source
into a modules dir and recompiles krampus with the modules compiled in. Keeps
the single reviewed binary, but requires the Rust toolchain and recompiles on
every update. Good for a devs-only tool; poor for binary users, which is who we
ship releases for.

**C — Dynamic libraries loaded at runtime (rejected).** Fetch prebuilt
`.so`/`.dll`/`.dylib` and load them into the process. True hot-load, but Rust
has no stable plugin ABI (fragile across compiler versions), it is full native
code execution in-process, and no mainstream tool does it. Strictly worse than A
on safety with no real gain.

## How it works

### What a module is

A single executable named `krampus-<name>` (`krampus-<name>.exe` on Windows). It
does one tool's work. It can be written in any language — the contract is a
subprocess call, not a Rust API — though the project's own modules will be Rust.

A module does **not** describe itself to krampus and does **not** prompt the
user. All of its metadata (category, about, the questions to ask) lives in the
index manifest, so krampus can render the menu entry and collect answers
*without running the module*. The module is executed only when the user chooses
to run that tool.

### What a source is: the index manifest

A **source** is a URL to a JSON manifest. The monorepo that holds the manifest
also publishes the module binaries (e.g. as release assets); krampus only ever
fetches the manifest URL and the asset URLs it names. No git client is required.

The user gives the address of a GitHub or GitLab repo, and krampus reads
`krampus.json` from the top of it. For any other place, the address of the file
itself works. Addresses have to be https, except for a list on this computer, so
authors can try their modules.

The source's name comes from its address, never from the file, so a list cannot
claim to be somebody else.

The shape of `krampus.json`:

```json
{
  "modules": [
    {
      "name": "scan",
      "category": "wifi",
      "about": "List Wi-Fi networks in range.",
      "version": "0.1.0",
      "questions": [
        { "name": "iface", "ask": "Which interface?", "required": false }
      ],
      "needs_permission": false,
      "binaries": {
        "linux-x86_64":   { "url": "https://.../krampus-scan-linux", "sha256": "..." },
        "macos-aarch64":  { "url": "https://.../krampus-scan-macos", "sha256": "..." },
        "windows-x86_64": { "url": "https://.../krampus-scan.exe",   "sha256": "..." }
      }
    }
  ]
}
```

`questions` mirror the built-in `Question` type (name, ask, required). A
`"password": true` on a question and the `needs_permission` flag let krampus reuse its
existing secure-input and permission prompts, so a module never touches the TTY
for secrets (see Running a module).

### On disk

A per-user data dir (via the `dirs` crate), e.g.
`~/.local/share/krampus/` on Linux, the platform equivalent elsewhere:

```
krampus/
  settings.json                # whether to check, and krampus's own auto-update
  updates.json                 # when the last check was, and what it found
  modules.json                 # the sources, and every installed module with its details
  modules/krampus-<name>[.exe] # the installed programs
```

### The menu and navigation (keep it simple)

- The **main tool list** shows built-in tools and installed modules together,
  sorted the same way. A module is indistinguishable from a built-in in use.
- One extra entry, **"Manage modules"**, opens a small sub-menu:
  - **Add a source** — paste a URL. On a non-official source, show the
    not-reviewed warning and confirm.
  - **Installed** — list modules, their version, and "update available".
  - **Update** — update all, or one; pin/unpin a module to a version.
  - **Sources** — list, toggle auto-update per source, remove.
- When a newer krampus exists, one more entry appears: **"Update krampus"**, with
  the current and the new version. It is not there otherwise.
- On the command line: `krampus <module-name> …` runs a module just like a
  built-in; `krampus modules add|list|install|remove …` manages them; `krampus
  update` updates krampus itself.

Because `Tool` is entirely `&'static`, the menu/CLI gains a small **owned**
entry type that both a built-in `Tool` and an installed module map into, so the
list code renders and runs both. A built-in's run calls its `fn`; a module's run
execs the subprocess.

### First run and empty states

krampus must feel good the moment it is unzipped: no setup, and nothing that
needs a network to work.

- **Works immediately.** On first open the goat and warning show as always, and
  the menu lists the four built-in tools. They run with zero configuration and
  no network. The module system never stands between a new user and the tools.
- **No cost on open.** The menu is drawn before krampus touches the network or
  writes a file. Module folders are created the first time the user adds a source
  or installs a module.
- **Almost nothing to check yet.** With no modules installed, the background
  check only asks for the latest krampus version: one small request, after the
  menu is on screen. If it fails, first open looks exactly the same.
- **A gentle nudge, not a wall.** "Manage modules" carries a one-line hint on
  first run (e.g. "Add more tools — nothing installed yet"). The main list is
  never cluttered with setup prompts.
- **One-step official modules.** The official source URL is known to krampus, so
  Manage modules offers "Add official modules" as a single action — no URL to
  paste — then lists what is available to install. Adding a *third-party* source
  is the paste-a-URL path, with the not-reviewed warning.
- **Honest empty states.** Manage modules with no sources reads "No sources yet —
  add one to get more tools," not an error. An unreachable source or a failed
  install says what happened and how to retry, in krampus's own voice.

### Running a module (the contract)

1. krampus collects answers for the module's questions using its existing menu
   flow — including `ask::password` for password questions and `ask::permission`
   when `needs_permission` is set. Secrets never go on the command line.
   A password always has to be answered, and is not taken as an argument.
2. krampus checks the program against its checksum once more, and refuses to run it
   if it has changed since it was installed.
3. krampus runs the module binary and writes a JSON object of
   `{ "answers": { name: value, … } }` to the module's **stdin**. Questions that
   were left empty are not in it.
4. The module reads stdin, does its work, writes human-readable output to
   stdout/stderr. **Exit 0** = success; non-zero = failure, and krampus shows the
   output and returns to the list, matching how a built-in returns `Err`.

This keeps all secure input and permission logic inside krampus, and makes a
module trivial to write in any language.

### Update check and the "behind" indicator

The app must never wait on the network, and must stay fast however many modules
are installed. The order is strict:

1. **krampus starts and draws the menu immediately**, built only from local
   cached state. Startup does no network and is instant regardless of how many
   modules are installed.
2. **Then** a background worker checks for a newer krampus, and after that checks
   module status **one module at a time, in
   sequence** — load the module's current state, verify it against its source,
   move to the next. Walking them one by one (never all at once) keeps the work
   light and steady even with many modules, and never spikes the network or CPU.
   As each check returns, the `N modules behind` count ticks up; the menu stays
   fully usable the whole time. The worker keeps going while the user works, and
   quitting krampus never waits for it.
- The last check is cached, and there is one check a day at most, so most launches
  do no network at all. Changing an update setting makes the next start check again,
  and `krampus modules update` asks the sources right away.
- The count is on a line above the menu. The worker writes to that line itself,
  because the menu only redraws when a key is pressed.
- No network, or a source unreachable → no error in the user's face; the menu
  works, and Manage modules notes which module or source could not be reached.

### Updating krampus itself

- **Watch.** The background worker asks GitHub for the latest `krampus-cli`
  release, at most once a day, and compares its version with the running one.
  The request carries nothing about the user or the computer.
- **Tell.** A newer version shows one line, e.g. `krampus 0.3.0 is available`, and
  the "Update krampus" entry.
- **Update.** Download the program for this system, check it against the
  release's `SHA256SUMS`, run the new one with `--version` to prove it starts,
  then swap it into place. If any step fails, the old program stays and krampus
  says why. The new version is used from the next start.
- **Your choice.** Auto-update for krampus is its own toggle, off by default. The
  check itself can also be turned off, for networks where a tool must not make
  requests of its own.
- **When it cannot replace itself**, it says what to do instead: no permission to
  write to its folder, a copy built or installed with cargo, or a system with no
  ready-made program. Windows is in that last group today, because releases only
  have macOS and Linux programs, so there krampus links to the release.
- **Never backwards.** Only a higher version counts as an update.

Official modules must not take over the "latest release" of the repo, because the
watcher and the README's download commands both use it. Module releases are
published without the "latest" mark.

### Auto-update of modules

A per-source toggle, stored in `modules.json`, **off by default**. When on for a
source, the background check downloads and installs newer versions of that
source's modules (checksum-verified) instead of only reporting them. A pinned
module is never auto-updated. The official source may default to a gentle
"notify", never silent, unless the user turns auto-update on.

### Security posture

- **Listing never runs code.** Metadata comes from the manifest; a module binary
  runs only when the user picks that tool and answers its questions.
- **Checksum on every download.** A sha256 mismatch aborts the install; the
  partial file is removed.
- **Pinning.** A module can be pinned to a version/sha and is then never moved by
  update or auto-update.
- **Off-by-default auto-update**, per source and for krampus itself.
- **What a checksum proves.** It catches a broken or swapped download. It does not
  help if the repo itself is taken over, since the checksums live there too.
  Signed releases would, and are a possible later step.
- **A visible warning** when adding a non-official source and in Manage modules:
  third-party modules are not reviewed and run with your privileges. This mirrors
  the goat warning already in the tool.
- **Manifests are data.** krampus reads only the known fields; it never acts on
  free-form text in a manifest, never auto-adds a source, never "trusts" a key a
  manifest names.
- **No elevation.** A module runs as the current user. krampus does not run a
  module as root/admin.

### How the four built-ins fit

Decided by the user on 2026-12-27: they become modules too. Every tool is a crate in
`modules/` and is written once. krampus has `ports`, `hosts`, `hash` and `lock` built
in, so they are fast, offline and always there, and the same code is an official
module. An official module that is newer takes the place of the built-in one; a
module from anybody else never can, because it could collect the passwords typed
into `lock`.

### Publishing the official modules

A tag such as `modules-1` builds every module for Linux and both kinds of Mac, puts
them in a release without the "latest" mark, and then writes `krampus.json` on `main`.
`.github/list.py` makes that list from what the programs say about themselves.

### New dependency

krampus has no HTTP client today. This needs one. Proposed: **`ureq`** with
`rustls` — blocking (fits krampus's simple synchronous style), links statically,
cross-platform. Its encryption is partly written in C, so building krampus needs a
C compiler; running it does not. Plus **`dirs`** for the data dir and a JSON
crate (**`serde`/`serde_json`**) for the manifest and state files.

### Authoring and docs

Two authoring paths now exist. The existing plugin-guide site teaches writing a
compiled-in Rust tool (for the core repo). A new section teaches **publishing a
module**: write a `krampus-<name>` program that reads the stdin JSON contract,
build it per OS, and list it in an index manifest. The manifest schema and the
stdin contract get documented. (This can land as a follow-up right after the
code; the design names it so it isn't forgotten.)

## Left to the builder / calls made

Sensible defaults chosen here; a builder may adjust the first three without
changing what gets built:

- Exact manifest field names and the on-disk file names (shapes above are the
  intent).
- The stdin JSON contract's exact keys, and how a module reports a structured
  error vs. plain output.
- Update-check cadence/caching (proposed 24h) and the HTTP crate (proposed
  `ureq` + `rustls`).
- The owned menu-entry type that unifies built-ins and modules.

Decided by the user: official modules live in this repo, `krampus-cli`.

Open for the user (would change what gets built):

- **First real module.** A concrete first module to prove the path end to end
  (a simple one, e.g. a `wifi scan` or an `encoding` tool). Needed before the
  system is worth shipping.

## Rollout (suggested phases)

1. Data dir, state files, manifest fetch + checksum, install/remove one module
   from a given manifest URL (no menu yet; CLI only). Tests for fetch, checksum,
   path handling.
2. Menu integration: unified entry type, modules in the list, Manage modules
   sub-menu, run-a-module subprocess contract. Tests for the contract and menu.
3. The background worker: the krampus version watcher and self-update, the module
   "behind" indicator, pinning, the auto-update toggles. Tests for version
   comparison, the toggles, and an update that fails halfway.
4. The official index in this repo + one real module end to end; docs-site "publish a
   module" section.

Each phase ships tested, matching the project's rule that every feature has
tests run in CI.
