---
title: "What's new"
description: "Every dedupd release and what it brings, and what is planned next."
headline: "What's new"
lead: "Every release of dedupd, newest first."
order: 4
---

## Clearer safety messages

*v0.7.1, December 20, 2026*

Small corrections to the safety checks from 0.7.0.

- A stopped model shows the right number of serious findings
- Clearer wording about when ClamAV runs

## Downloads are checked

*v0.7.0, December 20, 2026*

dedupd checks a model before it downloads the weights, and again before your apps get it. If it finds something serious, it stops and shows you why. [See what is checked](/safety/)

- Checks file names, GGUF and safetensors files, chat templates and Hugging Face's own scan
- Virus scanning, if you have ClamAV
- Override a stop in the app, with your login password
- Use `dedupd` from Terminal, and teach it to a coding assistant

## Continue stopped downloads from the menu bar

*v0.6.1, December 19, 2026*

When a download stops, the menu bar shows the reason and what you can do about it.

## Delete a model everywhere at once

*v0.6.0, December 19, 2026*

Remove a model from every app, from dedupd and from attached archives in one step. You see the list of files first.

- Right-click menus on every list
- The memory each model needs
- Your own colors and limits for what fits your Mac

## See which app runs a model

*v0.5.2, December 10, 2026*

Search results and your library show whether a model runs on your Mac, and in which app.

- Green, orange and red rows for what fits, is tight or can't run
- A switch that shows only what runs on your Mac

## Know what fits your Mac

*v0.5.0, December 10, 2026*

dedupd compares a model with your GPU memory before you download it, and recommends a version of GGUF models.

- Image and speech models are no longer offered to apps that can't run them
- Downloading one version no longer brings other weight files with it

## Built and signed on GitHub

*v0.4.0, December 10, 2026*

No changes in the app. From this version, you can verify that the download was built from the public source code.

## External disks and favorites

*v0.3.0, November 21, 2026*

Share models between apps that keep them on an external disk, and archive models to several disks.

- Star your favorite models, and bring in your likes from Hugging Face
- dedupd checks for updates and offers new versions

## Archive and restore from the app

*v0.2.0, November 16, 2026*

Move a model to another disk and bring it back from your library, with progress along the way.

- An Activity screen with everything dedupd has done
- Ollama's own reason when it can't take a model

## The first release

*v0.1.0, November 12, 2026*

Download a model once and use it in Ollama, LM Studio, Bionic and Hugging Face tools.

- Finds the models you already have and frees the space of duplicates
- 4-bit and 8-bit MLX models in Ollama, without a second full copy

## Coming next

These are planned, and there are no dates yet. The details are in the [roadmap](https://github.com/descoped/dedupd/blob/main/docs/roadmap.md).

- See all versions of a model together, and get the right one for each app
- Download from ModelScope as well as Hugging Face
- Run dedupd on Linux with NVIDIA GPUs, from the command line
- Use it with more apps
