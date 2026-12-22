---
title: "The command line"
description: "Reference for the dedupd command: every command, its options and the settings in config.toml."
---

# The command line

`dedupd` is one command. `cargo build --release` leaves it at `target/release/dedupd`; `dedupd install` copies it to
`~/.dedupd/bin/dedupd` and runs the daemon from there. The macOS app carries the same command inside it.

The command line works on the store directly, also while the daemon runs. `pull` and `activate` are handed to the
daemon when one is running, so one process does the downloading. `archive --apply` and `restore` are also handed
over, because the daemon must not download a model while its files are being moved.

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

`dedupd apps` prints the Mac's chip and memory. For a stored model, `dedupd apps org/repo` also prints its
[memory fit](app.md#memory-fit) and its [estimated memory use](app.md#estimated-memory-use).

The apps are named `bionic`, `ollama` and `hf` (the Hugging Face cache; `mlx` and `llama.cpp` mean the same).

## Download and activation

| Command | What it does |
|---|---|
| `dedupd pull <model> --for <apps>` | Download a model into the store once and activate it in the apps, as clones. `--include '*Q8_0*.gguf'` takes only matching files. A forbidden finding in the [safety check](safety.md) stops the command. An [override](safety.md#override) is available only in the app. |
| `dedupd activate <model> --for <apps>` | Activate a stored model in apps, without contacting Hugging Face. |
| `dedupd deactivate <repo> [--from <apps>]` | Remove a model from apps; the stored copy remains. Lists what it would remove; `--apply` removes it. |
| `dedupd adopt` | Take the models the apps already hold into the store, without changing the apps' files. `--dry-run` writes nothing. |
| `dedupd reclaim` | Replace app files that duplicate stored content with clones, which frees their space. `--dry-run` only shows. |

## Status and verification

| Command | What it does |
|---|---|
| `dedupd status` | What the store holds and which app files it covers. `--json` for scripts. |
| `dedupd models` | The models in the library, each with its editions (the repositories that hold it in some format), their size and the apps that have them. `--json` for scripts. |
| `dedupd apps` | The formats and placement methods of each app. With `org/repo`: the compatibility of that stored model with each app. |
| `dedupd verify` | Hash every stored file and compare it with its name. `--archive` checks the copies in the backup archive. A file that is not on this Mac while its archive's disk is away is reported as not checked, not as missing. |

## Archives

| Command | What it does |
|---|---|
| `dedupd backup [dir]` | Copy the store and the database to the backup archive. |
| `dedupd archive <repo> [--to <name>]` | Move one model to an archive: out of every app and off the internal disk. Without `--to`, the backup archive, or the only archive there is. Lists what would happen; `--apply` does it. |
| `dedupd restore <repo> [--to <name>]` | Copy an archived model back into the store named, from another store or any attached archive that holds it. Without `--to`, the store in dedupd's home. |

## Removal

| Command | What it does |
|---|---|
| `dedupd forget <repo>` | Remove a model's records from the library, so that `gc` can remove its files. Lists them first; `--apply` removes them. Refused while an app holds the model. |
| `dedupd delete <repo>` | Permanently delete a model from every app, the library, every store and every attached archive. A file another model uses stays. Lists what it would remove; `--apply` removes it. |
| `dedupd gc` | Show stored files nothing refers to; `--apply` removes them, here and in every archive (while the disk of a store or an archive is away, or a copy cannot be removed, their records stay so a later `gc` removes the copies there). `--offload` also lists local copies of files that are in the backup archive and in no app, each with the model and path it is kept under where a kept model lists it. |

## The daemon

| Command | What it does |
|---|---|
| `dedupd serve` | Run the daemon in the foreground. One daemon runs on a home; a second one is refused. |
| `dedupd install` | Run the daemon at login, as a launchd agent. `--env` also points apps started from the Dock or Finder at it. |
| `dedupd uninstall` | Stop the daemon and remove the agent. The store stays. |
| `dedupd stop` / `dedupd start` | Stop the daemon until the next login, and start it again. `stop` and `uninstall` also take `HF_ENDPOINT` out of the login session when it names the daemon's address. |
| `dedupd agent` | Whether the agent is installed and running. `--json` for scripts. |
| `dedupd env` | Print the settings that point Hugging Face tools and Ollama at the daemon. |
| `dedupd docs` | Describe the command line as a skill for a language model: `dedupd docs` prints the skill (what dedupd is, how to use it safely, and an index of every command), `dedupd docs <command>` one command's arguments, options, defaults and values, `dedupd docs --all` every command, and `dedupd docs --install` writes the skill into `~/.claude/skills/dedupd/` (`--dir` names another skills folder). It needs no home and no daemon. |
| `dedupd shell-command install` | Put `dedupd` on your search path: a symbolic link, `~/.local/bin/dedupd` unless `--dir` names another folder, to the program inside the app. `remove` takes the link away and `status` says where it leads (`--json` for scripts). |
| `dedupd scanner status` | Whether ClamAV is on this Mac, whether dedupd has set it up, and the date of its signatures. |
| `dedupd scanner update` | Fetch signatures with your ClamAV's `freshclam` into dedupd's own folder (`<home>/scanners/clamav`). The first time this sets ClamAV up for dedupd (about 115 MB); the daemon then does it about once a day. dedupd installs nothing. |

The app's Settings (General, Command line) does the same as `dedupd shell-command install`. The link points at the
program inside the app (`Dedupd.app/Contents/Helpers/dedupd`), so it stays valid when the app is updated. The folder
belongs to you, so no password is required. The command links only to a program inside an app, not to a build folder,
and never overwrites or removes a file it did not create. If the shell does not find `dedupd` afterwards, add the
folder to the search path (`export PATH="$HOME/.local/bin:$PATH"` in `~/.zshrc`); the command prints the line when the
folder is not on the path it was run with.

When the daemon runs, `pull`, `activate`, `deactivate --apply`, `archive --apply`, `restore`, `delete --apply`,
`forget --apply` and `gc --apply` are sent to it, so one process downloads and removes. Without a daemon the command
does the work itself.

The daemon cuts its log (`~/.dedupd/daemon.log`) back to the last megabyte when it starts and finds it larger than
16 MB.

`dedupd env` prints:

```sh
# Hugging Face tools (hf, huggingface_hub, mlx_lm, llama.cpp): add to ~/.zshrc
export HF_ENDPOINT=http://127.0.0.1:8642

# Apps started from the Dock or Finder: run once per login, or use
# `dedupd install --env` to have the daemon do it.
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
| `--endpoint <url>` (or `DEDUPD_HF_ENDPOINT`) | The Hugging Face endpoint. Default `https://huggingface.co`. |

## Settings

`~/.dedupd/config.toml`. Every line is optional; the app's Daemon screen edits the same file.

```toml
# The backup archive: a folder on another disk that gets a copy of every stored file.
archive = "/Volumes/Archive/dedupd"

# The address the daemon listens on. It must be an address of this Mac itself
# (127.0.0.1, [::1] or localhost); any other is refused.
listen = "127.0.0.1:8642"

# The Hugging Face endpoint the daemon fetches from. Default https://huggingface.co.
# --endpoint and DEDUPD_HF_ENDPOINT take precedence.
hf_endpoint = "https://huggingface.co"

# Set HF_ENDPOINT to the daemon's address for apps started from the Dock or Finder,
# through launchctl setenv when the daemon starts. Default false; `dedupd install --env` sets it to true.
set_env = false

# The app folders, when they are not in the usual place.
bionic_models = "/Users/you/.lmstudio/models"
ollama_models = "/Users/you/.ollama/models"
hf_cache = "/Users/you/.cache/huggingface/hub"

# Replace duplicate app files with clones in the background. Default true.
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

For evaluation without affecting existing models, use a separate home whose `config.toml` points the three
application directories at scratch directories:

```sh
dedupd --home /tmp/dedupd-trial status
```

## Skill for language models

`dedupd docs` prints a reference of the command line as a skill for assistants such as Claude Code. It is generated from
the command definitions, so it always matches the installed version. The first lines name that version.

`dedupd docs --install` writes `SKILL.md` and `references/commands.md` to a folder named `dedupd` under the skills
folder. The installed copy is a snapshot; run the command again after an update.

The skill states that commands that change files list their effects and require `--apply`, that the command line cannot
override the safety check, and that a scratch home is available for evaluation.
