---
title: "What's new"
description: "Release history of dedupd, with the changes in each version, and planned features."
headline: "Release history"
lead: "Changes in each version of dedupd, newest first."
order: 4
---

## Models in the ModelScope cache

*v0.11.0, December 22, 2026*

Models from ModelScope can be activated in `~/.cache/modelscope`, the folder that ModelScope's own tools read.

- `modelscope` and `mlx_lm` load an activated model without downloading it again
- Models that these tools downloaded are added to the library, and duplicates are replaced with APFS clones
- `dedupd pull modelscope.cn/<organization>/<model> --for modelscope` in Terminal
- The Library, Favorites and `dedupd list` have a Source column: Hugging Face or ModelScope

`mlx_lm` reads the ModelScope cache when `MLXLM_USE_MODELSCOPE=True` is set. vLLM reads it too, but has not been tested with dedupd.

## Reorganized command line

*v0.10.0, December 22, 2026*

The `dedupd` command in Terminal has one verb for each action on a model, and `dedupd daemon` for the background service.

- `dedupd list`: the models in the library, with format, size, apps and state
- `dedupd show <model>`: versions, apps, memory fit and file checks of one model
- `dedupd status`: the daemon, the stores, the archives and stopped downloads
- `dedupd daemon install`, `start`, `stop`, `restart` and `status`
- `dedupd cleanup` removes unused files, and `dedupd dedupe` replaces duplicate files with clones
- `deactivate`, `archive`, `delete` and `cleanup` ask for confirmation. `--dry-run` only prints the list, `--yes` skips the question
- `dedupd deactivate` reports an error for a model that is not in the library

The [earlier command names](https://github.com/descoped/dedupd/blob/main/docs/command-line.md#earlier-names) still work. Scripts that ran `deactivate`, `archive` or `delete` without `--apply` to print the list must use `--dry-run`.

## ModelScope as a second model source

*v0.9.0, December 22, 2026*

Discover searches ModelScope (modelscope.cn) as well as Hugging Face. The Source menu selects the site.

- Models from ModelScope can be downloaded, activated in Ollama, LM Studio and Bionic, archived, restored and deleted
- A file that both sites publish is stored once
- The Library and Favorites mark models from ModelScope
- `dedupd pull modelscope.cn/<organization>/<model>` in Terminal
- Models in Ollama show as verified instead of "Not fully checked"
- The app can be [packaged without ModelScope](https://github.com/descoped/dedupd/blob/main/docs/development.md#packaging-without-modelscope)

ModelScope models that need a login or accepted terms are not supported.

## More files checked, and deletes that finish

*v0.8.2, December 22, 2026*

The safety check reads files and chat templates it skipped before. Delete removes the remaining copies when a disk that was away is attached again.

- Checks the chat template and system prompt that Hugging Face supplies for Ollama, before the download and before activation
- Blocks a model file with data between its tensors
- Shows a caution for a file ClamAV did not scan in full, such as one larger than about 2 GB
- Clean Up removes copies of deleted models from a store or an archive that was not attached
- Models from Ollama's own library can be deleted
- Model names match with any capital letters

## GGUF and MLX editions grouped by model

*v0.8.1, December 22, 2026*

The Library and Discover show one row for each model. The row opens to its GGUF, MLX and other editions, each with its size and the apps that have it.

- Names the fully downloaded edition that every app using the model can run, and the disk space that deleting the others frees
- GGUF downloads include the settings Ollama needs, so a stored model can be activated in Ollama while Hugging Face is offline
- `dedupd models`: the stored models and their editions in Terminal
- Arrow keys open and close a row
- One running copy of the app: opening a second copy shows the window of the first

## Window fits every Mac screen

*v0.7.2, December 22, 2026*

The main window can be 960 points wide. Earlier versions needed 1300 points and extended past the edge of smaller screens.

- Fixed a crash during the layout of a narrow window
- Resizable inspector that keeps its width
- Library, Discover and Downloads hide columns or figures in a narrow window
- Reworded buttons, settings and messages

## Corrected finding count

*v0.7.1, December 20, 2026*

The message for a blocked model counted warnings as blocking findings. It now counts only the findings that block the model.

- The Virus scanner card states when `clamd` starts and stops

## Safety checks and ClamAV scanning

*v0.7.0, December 20, 2026*

dedupd inspects file types, GGUF and safetensors headers, chat templates and Hugging Face scan results before it downloads the weights, and inspects the stored files before activation. [Safety checks](/safety/)

- Scans scripts, pickle files and archives with your ClamAV installation
- Override of a blocked model in the app, with your login password
- `dedupd` command in Terminal
- `dedupd docs --install`: the command reference as a skill for Claude Code

## Retry stopped jobs from the menu bar

*v0.6.1, December 19, 2026*

The menu bar panel shows why a download or activation stopped, with the same actions as the Downloads screen.

## Delete models

*v0.6.0, December 19, 2026*

Delete removes a model from all apps, the store and attached archives. It lists the files first and keeps files that another model uses.

- Context menus in every list
- Estimated memory use per model and quantization
- Configurable limits and colors for models that fit, are tight or are too large

## Compatible apps per model

*v0.5.2, December 10, 2026*

Discover and Library show which installed apps can run a model on your Mac.

- Rows colored by result: runs, tight, can't run
- Filter for models that run on your Mac

## GPU memory check

*v0.5.0, December 10, 2026*

dedupd compares the size of the weights with the memory macOS allows the GPU to use, and recommends a GGUF quantization.

- Image and speech models are no longer offered to Ollama and Bionic
- A quantization is downloaded without the other weight files of the repository

## Release builds on GitHub Actions

*v0.4.0, December 10, 2026*

No changes to the app or the daemon. Releases are built, signed and notarized on GitHub, with build attestations for each file.

## External disks, favorites and updates

*v0.3.0, November 21, 2026*

One store per APFS volume, so apps with models on an external disk can share them. Several named archives.

- Favorites, with import of your Hugging Face likes
- Daily check for new versions
- Archive copies are read back before the local file is deleted

## Archive and restore in the app

*v0.2.0, November 16, 2026*

Archive a model to another disk and restore it from the Library, with progress and speed.

- Activity screen: every activation, deactivation, archive and restore
- Shows Ollama's error when it rejects a model

## First release

*v0.1.0, November 12, 2026*

One content-addressed store with APFS clones for Ollama, LM Studio, Bionic and the Hugging Face cache.

- Deduplicates existing models
- 4-bit and 8-bit MLX models in Ollama without a second copy of the weights
- Local Hugging Face and Ollama registry endpoints on port 8642

## Planned

No release dates are set. Details are in the [roadmap](https://github.com/descoped/dedupd/blob/main/docs/roadmap.md).

- ModelScope models that need a login or accepted terms
- Linux with NVIDIA GPUs, command line only
- More apps
