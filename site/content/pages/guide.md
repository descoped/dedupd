---
title: "Guide"
description: "Install dedupd on macOS, download models from Hugging Face and ModelScope, activate them, deduplicate existing models, archive to an external disk, and use the command line and the local Hugging Face endpoint."
headline: "Install and use dedupd"
lead: "Install the app, start the daemon and download a model to several apps. The same operations are available on the command line."
order: 3
---

## Install

1. Download the disk image and drag dedupd to Applications.
2. Open dedupd from Applications. It runs in the menu bar.
3. Open the Daemon screen and select "Install and Start".

The daemon is a launchd agent. It downloads models, creates the clones and starts at login. It runs independently of the app. The app checks for updates once a day and asks before it installs one.

## Download a model

1. On the Discover screen, select Hugging Face or ModelScope in the Source menu and search, or paste a model URL.
2. Select a version. dedupd recommends a GGUF quantization for your GPU memory.
3. Select the target apps, then Download.

An interrupted download continues with the parts that are missing. To add a stored model to another app, select Activate on the Library screen. The weights are not downloaded again.

![The Discover screen: the Source menu, models with their memory fit, and the recommended GGUF quantization of one model](images/discover.png)

The Downloads screen shows the queue. Downloads can be paused, continued and cancelled, and continue after a restart of the Mac.

![The Downloads screen: one model downloading, one queued, one that needs its terms accepted, and one activated in Bionic](images/downloads.png)

## Download from ModelScope

Paste the URL of the model's page, or write its name with the host in front:

```sh
dedupd pull modelscope.cn/Qwen/Qwen2.5-0.5B-Instruct-GGUF:Q2_K --for ollama,bionic
```

The Source column of the Library and Favorites shows ModelScope. In Ollama it is listed as `modelscope.cn/Qwen/Qwen2.5-0.5B-Instruct-GGUF`. No account is needed. Models that need a login or accepted terms are not supported.

To load a model with ModelScope's own tools or `mlx_lm`, activate it in the ModelScope cache (`~/.cache/modelscope`):

```sh
dedupd pull modelscope.cn/mlx-community/SmolLM-135M-Instruct-4bit --for modelscope
MLXLM_USE_MODELSCOPE=True mlx_lm.generate --model mlx-community/SmolLM-135M-Instruct-4bit --prompt "Hello"
```

## Save favorites

Select the star beside a model's name to add it to the Favorites screen. If you are signed in with `hf auth login`, the models you like on Hugging Face are added once an hour, or when you select Sync Now. dedupd doesn't change your likes on Hugging Face.

## Deduplicate existing models

The daemon scans the model folders of Ollama, LM Studio and Bionic, and the Hugging Face and ModelScope caches, when they change and every 5 minutes. It hashes new files, clones them into the store and replaces duplicates with APFS clones of identical content.

The Storage screen shows the disk space saved. Use `df` to verify it. Finder and `du` can count each clone at full size.

![The Storage screen: the disk, the space saved by sharing, and where the files are](images/storage.png)

## Compare the editions of a model

The Library lists one row for each model. Open the row to see its GGUF, MLX and other editions. Each edition is a separate download with its own weights, so two editions use the disk space of both.

Select the model to see which fully downloaded edition all your apps for it can run, and how much disk space you free by deleting the others. dedupd deletes an edition only after you confirm the list of files.

![The Library screen: a model with a GGUF and an MLX edition, and the space freed by deleting one of them](images/library-editions.png)

Repositories on Hugging Face that do not name their base model keep a row of their own.

## Archive to another disk

1. Add the disk under Archives on the Storage screen.
2. Select Archive… on a model in the Library.

dedupd copies the files, reads the copy back and verifies its SHA-256 before it deletes the local files. Restore copies the model back to the store.

One archive can be the backup archive, which receives a copy of every downloaded file.

If an app keeps its models on an external disk, add a store on that disk under Stores on the Storage screen.

## Remove models

| Action | Effect |
|---|---|
| Deactivate | Removes the model from one app. The files stay in the store |
| Archive | Moves the files to another disk |
| Delete | Removes the model from all apps, the store and attached archives |

Each action lists the affected files and asks for confirmation.

## Gated models

Accept the terms on the model's Hugging Face page and sign in. dedupd uses the same token as `hf`:

```sh
hf auth login
```

## Command line

Open Settings, General and select Install under Command line.

```sh
# Download a GGUF quantization to Ollama and LM Studio
dedupd pull bartowski/SmolLM2-135M-Instruct-GGUF:Q4_K_M --for ollama,bionic

# Add the stored model to the Hugging Face cache
dedupd activate bartowski/SmolLM2-135M-Instruct-GGUF:Q4_K_M --for hf

# List the models in the library
dedupd list

# Show the versions, apps and memory fit of one model
dedupd show bartowski/SmolLM2-135M-Instruct-GGUF

# Show the daemon, the stores and the disk space shared
dedupd status
```

The target `bionic` is the models folder shared by LM Studio and Bionic. Commands that remove files print the list and ask for confirmation. `--dry-run` only prints the list.

`dedupd skill install` installs the command reference as a skill for Claude Code.

## Local Hugging Face endpoint

The daemon serves the Hugging Face Hub API on port 8642. Set `HF_ENDPOINT`, and `huggingface_hub` downloads through the store:

```sh
export HF_ENDPOINT=http://127.0.0.1:8642
```

Stored models are served without a connection to Hugging Face. Gated and private models require Hugging Face to confirm your access.

## Reference

- [Commands and settings](https://github.com/descoped/dedupd/blob/main/docs/command-line.md)
- [App screens](https://github.com/descoped/dedupd/blob/main/docs/app.md)
- [Architecture](https://github.com/descoped/dedupd/blob/main/docs/how-it-works.md)
- [Report an issue](https://github.com/descoped/dedupd/issues)
