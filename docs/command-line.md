---
title: "The command line"
description: "Reference for the dedupd command: every command, its options and the settings in config.toml."
---

# The command line

`dedupd` is one command. The macOS app carries it, and `cargo build --release` leaves it at `target/release/dedupd`.
`dedupd --help` lists the commands and `dedupd <command> --help` a command's options.

A verb acts on models: `dedupd list`, `dedupd pull`, `dedupd delete`. The daemon and the tools have commands of their
own: `dedupd daemon start`, `dedupd scanner update`.

Version 0.9.0 and earlier used other names for some commands. [Earlier names](#earlier-names) lists them; they still
work.

## Model names

| Form | Selects |
|---|---|
| `org/repo` | the whole repository |
| `org/repo:Q4_K_M` | one quantization of a GGUF repository |
| `org/repo:Model-Q4_K_M` | one GGUF file by its name without `.gguf`, for a repository where two files carry the same quantization |
| `org/repo@revision` | a branch, tag or commit |

One quantization of a GGUF repository comes with the repository's small files and its vision add-on (a file with
`mmproj` in its name). Weights of other editions in the same repository, such as `.safetensors` files, are left
out; `--include` takes them. A draft model (`mtp-…`, `…-draft`) is chosen by its own name.

In zsh, put the name in quotes when it comes from a variable: `"${repo}:Q4_K_M"`. Without them `:Q` is read as a
zsh modifier and the tag is lost.

A command that works on every file of a model (`deactivate`, `archive`, `restore`, `delete`) takes `org/repo` and refuses
a quantization or a revision. A model that is not in the library is an error.

The apps are named `bionic`, `ollama`, `hf` (the Hugging Face cache; `mlx` and `llama.cpp` mean the same) and
`modelscope` (the [ModelScope cache](apps.md#the-modelscope-cache)).

## Models

| Command | What it does |
|---|---|
| `dedupd list` (or `ls`) | The models in the library: the site each is from, format, size, the apps that have them, and whether they are active, stored only or archived. `--app ollama` lists the models of one app, `--archived` the archived ones. |
| `dedupd show <model>` | One model: its source and commit, the apps that have it, the result of comparing its files with the source, and for each stored version the [memory fit](app.md#memory-fit) and which apps can take it. `--all` adds the quantizations that are not stored. |
| `dedupd pull <model> --for <apps>` | Download a model into the store once and activate it in the apps, as clones. `--include '*Q8_0*.gguf'` takes only matching files. A forbidden finding in the [safety check](safety.md) stops the command. An [override](safety.md#override) is available only in the app. |
| `dedupd activate <model> --for <apps>` | Activate a stored model in apps, without downloading it. |
| `dedupd deactivate <model> [--from <apps>]` | Remove a model from apps; the stored copy remains. |
| `dedupd archive <model> [--to <name>]` | Move one model to an archive: out of every app and off the internal disk. Without `--to`, the backup archive, or the only archive there is. |
| `dedupd restore <model> [--to <name>]` | Copy an archived model back into the store named, from another store or any attached archive that holds it. Without `--to`, the store in dedupd's home. |
| `dedupd delete <model>` (or `rm`) | Permanently delete a model from every app, the library, every store and every attached archive. A file another model uses stays. |

## Storage

| Command | What it does |
|---|---|
| `dedupd status` | The daemon, the stores, the archives, the space the apps' files share with the store, the virus scanner, and what needs your attention. |
| `dedupd adopt` | Add the models the apps already hold to the store, without changing the apps' files. `--from` names the apps to read, `--models-dir` another folder in the layout of Bionic's. `--offline` does not ask the source for its list of files, and `--rehash` hashes every file again. |
| `dedupd dedupe` | Replace app files that duplicate stored content with clones, which frees their space. |
| `dedupd cleanup` | Remove stored files that no model uses, here and in every archive. While the disk of a store or an archive is away, or a copy cannot be removed, their records stay so a later `cleanup` removes the copies there. `--offload` also removes local copies of files that are in the backup archive and in no app. |
| `dedupd backup [dir]` | Copy the store and the database to the backup archive. |
| `dedupd verify` | Hash every stored file and compare it with its name. `--archive` checks the copies in the backup archive. A file that is not on this Mac while its archive's disk is away is reported as not checked, not as missing. |

`--jobs` sets how many files `pull` downloads, and `adopt` and `verify` hash, at once (4 unless you say otherwise).

## Confirmation and scripts

`deactivate`, `archive`, `delete` and `cleanup` list what they will change and ask before they do it.

| Option | What it does |
|---|---|
| `-n`, `--dry-run` | Show the list and change nothing. `restore`, `adopt` and `dedupe`, which do not ask, have it too. |
| `-y`, `--yes` | Do it without asking. |
| `--json` | Print JSON. Available for `list`, `show`, `status`, `apps`, `verify`, `dedupe`, `daemon status`, `scanner status` and `shell-command`, and together with `--dry-run` for `deactivate`, `archive`, `delete`, `cleanup` and `restore`. |

Outside a terminal nobody can answer the question. The command then changes nothing without `--yes` and exits with
status 1.

## Tools

| Command | What it does |
|---|---|
| `dedupd apps` | The Mac's chip and memory, and for each app the installed version, the formats it takes and the placement methods. |
| `dedupd scanner status` | Whether ClamAV is on this Mac, whether dedupd has set it up, and the date of its signatures. |
| `dedupd scanner update` | Fetch signatures with your ClamAV's `freshclam` into dedupd's own folder (`<home>/scanners/clamav`). The first time this sets ClamAV up for dedupd (about 115 MB); the daemon then does it about once a day. dedupd installs nothing. |
| `dedupd skill show` | Print this command line's reference as a [skill for language models](#skill-for-language-models). |
| `dedupd skill install` | Write the skill into `~/.claude/skills/dedupd/`. `--dir` names another skills folder. |
| `dedupd shell-command install` | Put `dedupd` on your search path: a symbolic link, `~/.local/bin/dedupd` unless `--dir` names another folder, to the program inside the app. `uninstall` removes the link and `status` says where it leads. |

The app's Settings (General, Command line) does the same as `dedupd shell-command install`. The link points at the
program inside the app (`Dedupd.app/Contents/Helpers/dedupd`), so it stays valid when the app is updated. The folder
belongs to you, so no password is required. The command links only to a program inside an app, not to a build folder,
and never overwrites or removes a file it did not create. If the shell does not find `dedupd` afterwards, add the
folder to the search path (`export PATH="$HOME/.local/bin:$PATH"` in `~/.zshrc`); the command prints the line when the
folder is not on the path it was run with.

## Daemon

| Command | What it does |
|---|---|
| `dedupd daemon install` | Copy `dedupd` to `~/.dedupd/bin/dedupd` and run the daemon from there, now and at every login, as a launchd agent. `--env` also points apps started from the Dock or Finder at it. |
| `dedupd daemon uninstall` | Stop the daemon and remove the agent. The store stays. |
| `dedupd daemon stop` / `start` | Stop the daemon until the next login, and start it again. `stop` and `uninstall` also take `HF_ENDPOINT` out of the login session when it names the daemon's address. |
| `dedupd daemon restart` | Restart the running daemon, which makes it read `config.toml` again. Refused while a model is being archived, restored or deleted. |
| `dedupd daemon status` | Whether the daemon is installed and running. |
| `dedupd daemon env` | Print the settings that point Hugging Face tools and Ollama at the daemon. |
| `dedupd serve` | Run the daemon in this terminal. `--listen` names another address of this Mac. One daemon runs on a home; a second one is refused. |

The command line works on the store directly, also while the daemon runs. The commands that download or remove
(`pull`, `activate`, `deactivate`, `archive`, `restore`, `delete`, `cleanup`) are sent to the daemon when it runs, so
one process does that work. Without a daemon the command does it itself.

The daemon cuts its log (`~/.dedupd/daemon.log`) back to the last megabyte when it starts and finds it larger than
16 MB.

`dedupd daemon env` prints:

```sh
# Hugging Face tools (hf, huggingface_hub, mlx_lm, llama.cpp): add to ~/.zshrc
export HF_ENDPOINT=http://127.0.0.1:8642

# Apps started from the Dock or Finder: run once per login, or use
# `dedupd daemon install --env` to have the daemon do it.
launchctl setenv HF_ENDPOINT http://127.0.0.1:8642

# Ollama has no endpoint setting. Either let dedupd place the model:
dedupd pull org/repo:Q4_K_M --for ollama
# or pull through the daemon (the model name then carries its address):
ollama pull --insecure 127.0.0.1:8642/org/repo:Q4_K_M
```

## Options for every command

| Option | What it does |
|---|---|
| `--home <dir>` (or `DEDUPD_HOME`) | Where dedupd keeps its store and database. Default `~/.dedupd`. |
| `--hf-endpoint <url>` (or `DEDUPD_HF_ENDPOINT`) | The Hugging Face endpoint. Default `https://huggingface.co`. |

## Settings

`~/.dedupd/config.toml`. Every line is optional; the app's Daemon screen edits the same file.

```toml
# The backup archive: a folder on another disk that gets a copy of every stored file.
archive = "/Volumes/Archive/dedupd"

# The address the daemon listens on. It must be an address of this Mac itself
# (127.0.0.1, [::1] or localhost); any other is refused.
listen = "127.0.0.1:8642"

# The Hugging Face endpoint the daemon fetches from. Default https://huggingface.co.
# --hf-endpoint and DEDUPD_HF_ENDPOINT take precedence.
hf_endpoint = "https://huggingface.co"

# Set HF_ENDPOINT to the daemon's address for apps started from the Dock or Finder,
# through launchctl setenv when the daemon starts. Default false; `dedupd daemon install --env` sets it to true.
set_env = false

# The app folders, when they are not in the usual place.
bionic_models = "/Users/you/.lmstudio/models"
ollama_models = "/Users/you/.ollama/models"
hf_cache = "/Users/you/.cache/huggingface/hub"

# Replace duplicate app files with clones in the background, as `dedupd dedupe` does. Default true.
reclaim = true

# Days between full checks of the store; 0 turns them off. Default 7.
verify_days = 7

# Seconds between scans of the app folders when no change has been detected. Default 300.
scan_interval = 300

# Memory fit limits, in percent of the memory macOS makes available to the GPU: weights up to
# fit_up_to fit, up to tight_up_to are tight, and above that are too large. From 10 to 100, and
# fit_up_to not above tight_up_to.
fit_up_to = 80
tight_up_to = 100

# The most downloads at once, and bytes per second for all of them (0 is no limit).
max_connections = 8
speed_limit = 0

# ClamAV scanning, available after setup with `dedupd scanner update` (see the safety page).
# "auto" is the default; "off" disables scanning. clamav_dir names the folder that holds clamd and freshclam when
# they are not where Homebrew or MacPorts put them. clamd_socket names the socket of a clamd you
# run yourself, which dedupd then uses without any setup.
virus_scanner = "auto"
clamav_dir = "/path/to/clamav/bin"
clamd_socket = "/path/to/clamd.sock"

# The endpoints of the other model sources, by source.
[endpoints]
modelscope = "https://modelscope.cn"

# The caches of the other sources' own tools, by source, when they are not in the usual place.
[caches]
modelscope = "/Users/you/.cache/modelscope"

# More archives, each with a name. They hold only the models archived to them.
# The backup archive may be listed too, which gives it its name. The app's Storage
# screen edits this list, and the daemon uses a change at once.
[[archives]]
name = "Drawer"
path = "/Volumes/Drawer/dedupd"

# Additional stores, each on a separate APFS volume that holds app folders. Apps on
# that volume receive clones from it. The primary store in dedupd's home serves the
# internal disk. The app's Storage screen edits this list.
[[stores]]
name = "Envoy"
path = "/Volumes/Envoy/dedupd"
```

In TOML a setting that follows a `[table]` belongs to that table, so `[endpoints]`, `[[archives]]` and `[[stores]]` go last.

For gated repositories dedupd uses the same Hugging Face token as other tools: `HF_TOKEN`, or the token file written
by `hf auth login`. A client that reads a model through the daemon without a token of its own is served with that
token. Other requests to Hugging Face through the daemon (the account, datasets, spaces, uploads) need the client's
own token.

## Scratch home

For evaluation without affecting existing models, use a separate home whose `config.toml` points every
application directory (`bionic_models`, `ollama_models`, `hf_cache` and `modelscope` under `[caches]`) at a scratch directory:

```sh
dedupd --home /tmp/dedupd-trial status
```

## Skill for language models

`dedupd skill show` prints a reference of the command line as a skill for assistants such as Claude Code. It is
generated from the command definitions, so it always matches the installed version. The first lines name that version.
`dedupd skill show <command>` prints one command's reference and `dedupd skill show --all` every command's.

`dedupd skill install` writes `SKILL.md` and `references/commands.md` to a folder named `dedupd` under the skills
folder. The installed copy is a snapshot; run the command again after an update.

The skill states that commands that remove something need the owner's confirmation, that the command line cannot
override the safety check, and that a scratch home is available for evaluation.

## Earlier names

The names of version 0.9.0 and earlier still work until 1.0. Each prints a line on standard error that says the
current name.

| Earlier | Now |
|---|---|
| `models` | `list` |
| `apps <repo>` | `show <model> --all` |
| `place` | `activate` |
| `reclaim` | `dedupe` |
| `gc` (without `--apply`) | `cleanup --dry-run` |
| `gc --apply` | `cleanup --yes` |
| `--apply` | `--yes` |
| `forget` | `delete`, which also removes the files |
| `install`, `uninstall`, `start`, `stop`, `env` | `daemon install`, `daemon uninstall`, and so on |
| `agent` | `daemon status` |
| `docs`, `docs --install` | `skill show`, `skill install` |
| `shell-command remove` | `shell-command uninstall` |
| `adopt --app` | `adopt --from` |
| `--endpoint` | `--hf-endpoint` |

`deactivate`, `archive` and `delete` without `--apply` only listed what they would change and exited with status 0. They
now ask, and outside a terminal they exit with status 1; use `--dry-run` for the list.
