---
title: "Guide"
description: "Install dedupd on your Mac, download your first model, share the models you already have, archive to another disk, and use the command line."
headline: "Install and use dedupd"
lead: "Install the app, start the background service and download a model. dedupd also finds the models you already have and frees the space taken by duplicates."
order: 3
---

## Install

1. Download the disk image and drag dedupd to Applications.
2. Open dedupd. It lives in the menu bar.
3. Open the **Daemon** screen and select **Install and Start**.

The daemon is the background service that downloads and shares models. It starts at login and keeps working when the app is closed. dedupd checks for updates once a day and asks before it installs one.

## Download a model

1. Open **Discover** and search, or paste a Hugging Face link.
2. Pick a version. dedupd recommends one that fits your Mac.
3. Tick the apps you want it in and select **Download**.

The model shows up in each app you ticked. To add it to another app later, open it in **Library** and select **Activate**. Nothing is downloaded again.

![The Downloads screen: one model downloading, one queued, one that needs its terms accepted, and one activated in Bionic](images/downloads.png)

## Free disk space

You don't have to do anything. dedupd finds the models in Ollama, LM Studio, Bionic and the Hugging Face cache, and replaces duplicate files with shared ones. The contents stay identical and your apps keep working.

**Storage** shows how much space sharing saves. Finder and `du` may count a shared file at full size in every folder, so check the free space on the disk instead.

![The Storage screen: the disk, the space saved by sharing, and where the files are](images/storage.png)

## Archive to another disk

Add a disk under **Storage**, **Archives**. Then select **Archive…** on a model you rarely use. dedupd verifies the copy on the other disk before it removes the files from your Mac. **Restore** brings the model back.

One archive can also be your backup, with a copy of everything you download.

If an app keeps its models on an external disk, add a store on that disk instead, under **Storage**, **Stores**.

## Remove models

| Action | What it does |
|---|---|
| **Deactivate** | Removes the model from one app and keeps it in dedupd |
| **Archive** | Moves the model to another disk |
| **Delete** | Removes the model from every app, from dedupd and from attached archives |

dedupd shows you the files first and asks before it removes anything.

## Gated models

Accept the model's terms on its Hugging Face page, then sign in from Terminal. dedupd uses the same token:

```sh
hf auth login
```

## Command line

Open Settings, General and select **Install** under **Command line**. The basics:

```sh
# Download a model and add it to two apps
dedupd pull bartowski/SmolLM2-135M-Instruct-GGUF:Q4_K_M --for ollama,bionic

# Add a stored model to llama.cpp and other Hugging Face tools
dedupd activate bartowski/SmolLM2-135M-Instruct-GGUF:Q4_K_M --for hf

# See what is stored and how much is shared
dedupd status
```

LM Studio and Bionic share one models folder, which the command line calls `bionic`. Commands that remove files show a list first and need `--apply`.

If you work with a coding assistant such as Claude Code, `dedupd docs --install` adds a skill that teaches it every command.

## Local Hugging Face endpoint

Tools that download from Hugging Face can download through dedupd instead, so those models are stored and shared too. Set this address before you start the tool:

```sh
export HF_ENDPOINT=http://127.0.0.1:8642
```

Models you already have are served from your Mac, also when Hugging Face is down. Gated and private models still need Hugging Face to confirm your access.

## Technical reference

The full reference is on GitHub: [every command and setting](https://github.com/descoped/dedupd/blob/main/docs/command-line.md), [every screen of the app](https://github.com/descoped/dedupd/blob/main/docs/app.md) and [how dedupd works inside](https://github.com/descoped/dedupd/blob/main/docs/how-it-works.md). Found a problem? [Open an issue](https://github.com/descoped/dedupd/issues).
