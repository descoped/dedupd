---
title: "Guide"
description: "Install dedupd on macOS, download and activate models, deduplicate existing models, archive to an external disk, and use the command line and the local Hugging Face endpoint."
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

1. Search on the Discover screen, or paste a Hugging Face or ModelScope URL.
2. Select a version. dedupd recommends a GGUF quantization for your GPU memory.
3. Select the target apps, then Download.

An interrupted download continues with the parts that are missing. To add a stored model to another app, select Activate on the Library screen. The weights are not downloaded again.

![The Downloads screen: one model downloading, one queued, one that needs its terms accepted, and one activated in Bionic](images/downloads.png)

## Deduplicate existing models

The daemon scans the model folders of Ollama, LM Studio, Bionic and the Hugging Face cache when they change and every 5 minutes. It hashes new files, clones them into the store and replaces duplicates with APFS clones of identical content.

The Storage screen shows the disk space saved. Use `df` to verify it. Finder and `du` can count each clone at full size.

![The Storage screen: the disk, the space saved by sharing, and where the files are](images/storage.png)

## Compare the editions of a model

The Library lists one row for each model. Open the row to see its GGUF, MLX and other editions. Each edition is a separate download with its own weights, so two editions use the disk space of both.

Select the model to see which fully downloaded edition all your apps for it can run, and how much disk space you free by deleting the others. dedupd deletes an edition only after you confirm the list of files.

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
