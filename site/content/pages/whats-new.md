---
title: "What's new"
description: "New features in each dedupd release, and what is planned next."
headline: "What's new in dedupd"
lead: "The latest version is 0.7.1. Installed copies from 0.3.0 on offer the update by themselves."
order: 4
---

## 0.7: Safety checks

20 December 2026

- Every model is checked before its weights are downloaded, and again before it is added to an app.
- A model with a serious finding is stopped, with the reason. You can override it with your login password.
- Optional virus scanning with your own ClamAV.
- `dedupd` as a command in Terminal, and a skill for coding assistants.

Version 0.7.1 corrects the count of findings in the message of a stopped model.

## 0.6: Delete and right-click menus

19 December 2026

- Delete a model everywhere in one step, after you have seen the list of files.
- Right-click menus on every list.
- The memory each model needs, and your own limits and colours for what fits.
- Stopped downloads can be continued from the menu bar.

## 0.5: What fits your Mac

10 December 2026

- Every model shows whether it fits your GPU memory and which apps run it.
- One recommended version for each GGUF model.
- Image and speech models are no longer offered to apps that can't run them.

## 0.3: External disks and favorites

21 November 2026

- Share models on external disks, and archive to several disks.
- Favorites, including your Hugging Face likes.
- Automatic updates.

## Planned

- **Model families.** See all versions of a model together, and get the right one for each app.
- **ModelScope** as a second source, after Hugging Face.
- **Linux** with NVIDIA GPUs, as a command-line version.
- **More apps**, one at a time, each tested with the real app.

There are no dates yet. Details are in the [roadmap](https://github.com/descoped/dedupd/blob/main/docs/roadmap.md), and every release is listed on [GitHub](https://github.com/descoped/dedupd/releases).
