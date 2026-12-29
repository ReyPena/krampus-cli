# Creating a krampus plugin

A plugin, also called a module, is a program in any language and a `krampus.json` that says where to download it. Both live in the user's own repo, on GitHub or any other git service. Nobody has to accept it: people add the repo's address to krampus.

Only when the user wants the plugin to become part of krampus itself, read [official-plugins.md](official-plugins.md) instead. It is next to this file, or at https://raw.githubusercontent.com/ReyPena/krampus-cli/main/skills/krampus/official-plugins.md

A plugin asks a few questions, does one thing and prints the result. It helps people test or look after what they own or have permission to test. Do not make one that attacks, spies on or blocks other people.

## The repo

```
lines.py                      the program
test_lines.py                 its tests
krampus.json                  the list, at the top of the repo
README.md                     what it does and how to add it
LICENSE                       the user chooses; leave it out and say so when you cannot ask
.gitattributes                keeps the checksum right
.gitignore                    local.json, __pycache__/ and dist/
.github/workflows/test.yml    GitHub only
```

Ask the user for the address of the repo before you start, because the list needs it. This page makes the plugin `lines`. Use the plugin's own name everywhere it says `lines`.

## 1. The program

- Its answers come as JSON on standard input: `{"answers":{"file":"notes.txt","limit":"3"}}`. Every value is text. An optional question that was left empty is not in it.
- Standard input is used up by that, so everything the program has to know is a question in the list. It cannot ask by itself.
- It starts in the folder that the user is in. A path can start with `~/`, which the program has to expand.
- Print the result as plain text for a person. Krampus shows it as it is.
- Exit code 0 when it worked, also when the result is bad news for the user. When it could not do its job, print to standard error what to do about it, and exit with 1.
- Text from a file or a server can hold control codes. Show it as plain characters.
- Krampus downloads this one file and starts it directly, so it cannot use other files of the repo. A script needs a first line such as `#!/usr/bin/env python3`, uses only what comes with the language, and does not work on Windows.

```python
#!/usr/bin/env python3
"""Counts the lines of a file."""
import json
import os
import sys


def count_lines(path):
    with open(os.path.expanduser(path), "rb") as file:
        return sum(1 for _ in file)


def main():
    answers = json.load(sys.stdin)["answers"]
    try:
        print(f"{count_lines(answers['file'])} lines")
    except OSError as error:
        sys.exit(f"Cannot read the file: {error.strerror}")  # exits with 1


if __name__ == "__main__":
    main()
```

## 2. The list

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
        "macos-aarch64": { "url": "https://raw.githubusercontent.com/OWNER/REPO/v0.1.0/lines.py", "sha256": "<64 hex digits>" },
        "macos-x86_64": { "url": "https://raw.githubusercontent.com/OWNER/REPO/v0.1.0/lines.py", "sha256": "<64 hex digits>" },
        "linux-x86_64": { "url": "https://raw.githubusercontent.com/OWNER/REPO/v0.1.0/lines.py", "sha256": "<64 hex digits>" },
        "linux-aarch64": { "url": "https://raw.githubusercontent.com/OWNER/REPO/v0.1.0/lines.py", "sha256": "<64 hex digits>" }
      }
    }
  ]
}
```

- **name**, of the module and of each question: small letters, digits and dashes, starting with a letter, at most 32 characters. A question cannot be named `help`. A module cannot be named `modules`, `update`, `help`, `ports`, `hosts`, `hash` or `lock`.
- **category**, **about** and **ask**: one line, at most 200 characters. Use `network`, `encryption` or `web` when it fits, or a new category.
- **version**: three numbers, like `0.1.0`.
- **questions**: required ones first, and as few as possible. They are also the arguments of the command, in the same order.
- `"password": true` on a question hides what is typed. It has to be required too, and is never an argument. With a password question `key` and then an optional `limit`, the command is `krampus <name> [limit]`, and krampus asks for `key` in the terminal.
- `"needs_permission": true` on the module makes krampus ask if the user may test the target. Set it for everything that touches other machines.
- **binaries**: one entry for each system that it works on: `macos-aarch64`, `macos-x86_64`, `linux-x86_64`, `linux-aarch64`, `windows-x86_64`.
- **url**: the file at the tag of this version, `v0.1.0`. Never at a branch: the next change there breaks the checksum. See [the addresses](#4-share-it) for each git service.
- **sha256**: from `shasum -a 256 lines.py`, or `sha256sum lines.py` on Linux. Get it again after every change of the program.

One list can offer many modules.

Git can change line endings, and with them the checksum. This `.gitattributes` prevents that:

```
* -text
```

### A compiled program

It needs no other software, and is the way to support Windows. Build one file for each system, such as `lines-macos-aarch64`, and give each its own `url` and `sha256`. Go builds all of them on one computer:

```sh
CGO_ENABLED=0 GOOS=darwin GOARCH=arm64 go build -trimpath -o dist/lines-macos-aarch64 .
CGO_ENABLED=0 GOOS=darwin GOARCH=amd64 go build -trimpath -o dist/lines-macos-x86_64 .
CGO_ENABLED=0 GOOS=linux GOARCH=amd64 go build -trimpath -o dist/lines-linux-x86_64 .
CGO_ENABLED=0 GOOS=linux GOARCH=arm64 go build -trimpath -o dist/lines-linux-aarch64 .
CGO_ENABLED=0 GOOS=windows GOARCH=amd64 go build -trimpath -o dist/lines-windows-x86_64.exe .
```

Do not commit `dist`. Upload those exact files to a release of the repo, or to Downloads on Bitbucket, and use their download addresses. Building again can change the checksum.

## 3. Test it

Every plugin comes with tests. Test the functions, the whole program, and that the list still fits the program:

```python
import hashlib
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import lines

HERE = Path(__file__).parent


def run(**answers):
    return subprocess.run(
        [sys.executable, HERE / "lines.py"],
        input=json.dumps({"answers": answers}), capture_output=True, text=True,
    )


class Lines(unittest.TestCase):
    def test_counts(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder, "a.txt")
            path.write_text("one\ntwo\n")
            self.assertEqual(lines.count_lines(path), 2)
            self.assertEqual(run(file=str(path)).stdout, "2 lines\n")

    def test_says_what_is_wrong(self):
        result = run(file="/no/such/file")
        self.assertEqual(result.returncode, 1)
        self.assertIn("Cannot read the file", result.stderr)

    def test_the_list_fits_the_program(self):
        module = json.loads((HERE / "krampus.json").read_text())["modules"][0]
        checksum = hashlib.sha256((HERE / "lines.py").read_bytes()).hexdigest()
        for binary in module["binaries"].values():
            self.assertEqual(binary["sha256"], checksum)
            self.assertIn(f"/v{module['version']}/", binary["url"])


if __name__ == "__main__":
    unittest.main()
```

Run it with `python3 -m unittest`. A test may only connect to `127.0.0.1`.

On GitHub, `.github/workflows/test.yml` runs the tests for every change. On another service, run the same command in its own pipeline.

```yaml
name: Test
on: [push, pull_request]
permissions:
  contents: read
jobs:
  test:
    strategy:
      matrix:
        os: [ubuntu-latest, macos-latest]
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v7
      - run: python3 -m unittest
```

Then try it in krampus, before anything is published. `KRAMPUS_HOME` keeps this apart from the user's own krampus, and `local.json` is a copy of the list that downloads from this computer. Only a list on this computer may use `http`. In the folder of the repo:

```sh
export KRAMPUS_HOME="$(mktemp -d)"
sed 's#"url": "[^"]*/#"url": "http://127.0.0.1:8000/#' krampus.json > local.json
python3 -m http.server 8000 --bind 127.0.0.1 >/dev/null 2>&1 &
server=$!
sleep 1
krampus modules add http://127.0.0.1:8000/local.json --yes
krampus modules install lines
krampus lines README.md
kill $server
```

Run it as one command, or set `KRAMPUS_HOME` again each time. Use another port when 8000 is taken. For a compiled program, start the web server in `dist` and put `local.json` there. `--yes` says that the source is trusted. That is fine here, because you just made it for the user.

Krampus asks for a password or for permission in a terminal only. For such a plugin, test the program directly with a made-up password, and let the user run the last command:

```sh
chmod +x lines.py
echo '{"answers":{"file":"README.md"}}' | ./lines.py
```

## 4. Share it

| Git service | `url` of a file at the tag | What people add |
|---|---|---|
| GitHub | `https://raw.githubusercontent.com/OWNER/REPO/v0.1.0/lines.py` | `github.com/OWNER/REPO` |
| GitLab | `https://gitlab.com/OWNER/REPO/-/raw/v0.1.0/lines.py` | `gitlab.com/OWNER/REPO` |
| GitLab, in a subgroup or on another server | `https://HOST/PATH/-/raw/v0.1.0/lines.py` | `https://HOST/PATH/-/raw/HEAD/krampus.json` |
| Codeberg, Forgejo, Gitea | `https://codeberg.org/OWNER/REPO/raw/tag/v0.1.0/lines.py` | `https://codeberg.org/OWNER/REPO/raw/HEAD/krampus.json` |
| Bitbucket | `https://bitbucket.org/OWNER/REPO/raw/v0.1.0/lines.py` | `https://bitbucket.org/OWNER/REPO/raw/HEAD/krampus.json` |

The short address of a repo works for GitHub and GitLab only. For every other place, people add the `https` address of the `krampus.json` file itself, which has to end in `.json`. The repo has to be public, because krampus does not sign in.

The `README.md` says what the plugin does, which systems it works on, what has to be installed for it (such as Python 3), that it is only for what people own or have permission to test, and how to get it:

```sh
krampus modules add <what people add, from the table>
krampus modules install lines
krampus lines notes.txt
```

Publishing is public, so ask the user before you do it, or give them these commands. First the user makes a public repo on the website of the git service, without a README or license, or the push is refused. Uploading the files on the website instead makes no tag, and then nothing can be downloaded.

```sh
git init -b main
git add .
git commit -m "Add the lines plugin"
git tag v0.1.0
git remote add origin https://HOST/OWNER/REPO.git
git push origin v0.1.0 main
```

A compiled program goes in the release of that tag before `main` is pushed, so that the list never offers a file that is not there.

**It is done when it installs from its public address.** Do this yourself after the upload, or give it to the user as the last step:

```sh
export KRAMPUS_HOME="$(mktemp -d)"
krampus modules add <what people add, from the table> --yes
krampus modules install lines
krampus lines README.md
unset KRAMPUS_HOME
```

## A new version

Change the program, then `version`, the tag in every `url`, and every `sha256`. Run the tests, commit, and push a new tag together with `main`. Never move an old tag. Without a higher version, nobody gets it. People get it with `krampus modules update`. A git service can take a few minutes to show the new list.

## When it does not work

| Message | Reason |
|---|---|
| `is not a GitHub or GitLab repo` | Add the address of the `krampus.json` file instead |
| `There is nothing at` | The repo is private, the tag was not pushed, or the address is wrong |
| `does not match its checksum` | The program changed after `sha256` was written, or git changed its line endings |
| `The module list of ... is broken` | The rest of the message says which rule under [The list](#2-the-list) it breaks |
| `has no program for` | `binaries` has no entry for this system |
| `Cannot run` | The first line of the script is wrong, or its language is not installed |
