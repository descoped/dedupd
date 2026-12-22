# dedupd

**dedupd** /diːˈduːpt/, pronounced *deduped*.

Download a model once and use it in Ollama, LM Studio and MLX. See [dedupd.com](https://dedupd.com) for the guide.

![The Library screen of the dedupd app: four models, one of them opened to its two editions, the apps each is in, and one edition in full](docs/images/library.png)

Ollama, Bionic and LM Studio, the MLX tools, llama.cpp and `huggingface_hub` clients each keep their own copy of a
model in their own folder. A model used by several apps is therefore stored several times.

dedupd is a daemon that keeps each model file once, in a content-addressed store, and gives every app a *clone* of
it. To the app a clone is an ordinary file in the expected place; on disk it shares its blocks with the stored file
and takes no additional space. dedupd also acts as a local endpoint for Hugging Face tools and Ollama, and comes
with a command line and a macOS app.

## Features

- **One download for every app.** `dedupd pull org/repo:Q4_K_M --for ollama,bionic` downloads a model once and
  activates it in both apps as clones.
- **Adoption of existing models.** Models already in an app's folder are cloned into the store without changing the
  app's files. Duplicate copies are then replaced with clones of identical content, which frees their space.
- **Persistent storage.** Downloaded models are kept and verified against their sha256. They remain available when
  Hugging Face is unreachable or a model is removed there.
- **A local endpoint.** Hugging Face tools and Ollama can download through the daemon, which answers from the store
  and fetches what it does not have.
- **App profiles.** Each profile defines the formats an app supports, the placement method and the additional disk
  space, which are shown before activation.
- **Memory fit.** Discover and the Library rate each model against the memory available to the GPU, and list the apps
  that can run it. See [the app](docs/app.md#memory-fit).
- **Safety checks.** dedupd inspects file names, GGUF and safetensors headers and chat templates before it downloads the
  weights. A forbidden finding stops the download. See [Safety](docs/safety.md).
- **Optional ClamAV scan.** If ClamAV is installed and configured, dedupd scans scripts, pickle files, archives and
  executables after download, before activation. See [Safety](docs/safety.md#clamav-scanning).
- **Terminal command and assistant skill.** `dedupd shell-command install` adds `dedupd` to your search path.
  `dedupd skill show` prints the command reference as a skill for assistants such as Claude Code. See
  [the command line](docs/command-line.md).
- **Archives.** Copies of models on other disks, each with a name. One archive can receive a copy of every stored
  file. A single model can be archived off the internal disk to the archive chosen, and restored later.
- **Explicit removal.** Cleanup, deactivation, archiving and deletion list the affected files and require confirmation.

## Status

| | |
|---|---|
| Version | 0.11.0 |
| Platform | macOS 26 on Apple silicon |
| Apps | Ollama; Bionic and LM Studio; the Hugging Face cache (`hf`, `huggingface_hub`, `mlx_lm`, llama.cpp); the ModelScope cache (`modelscope`, `mlx_lm`) |
| Model sources | Hugging Face; ModelScope (open models), which can be [left out of a build](docs/development.md#packaging-without-modelscope) |
| Distribution | A notarised disk image of the app on the [releases page](https://github.com/descoped/dedupd/releases); the command and the daemon are inside it. Or built from source |
| Planned | ModelScope models with access terms, the Ollama library as a further source, and Linux with NVIDIA GPUs. See the [roadmap](docs/roadmap.md) |

## Requirements

- macOS 26 on Apple silicon.
- A file system with copy-on-write file cloning. On macOS this is APFS.
- A dedupd store on each volume that holds applications' model directories. A clone cannot span volumes; the
  store in dedupd's home serves the internal disk, and a store can be added on another disk.

dedupd does not substitute symbolic links, hard links or copies when cloning is unavailable.

## Install

Download `dedupd-<version>.dmg` from the [releases page](https://github.com/descoped/dedupd/releases), drag Dedupd to
Applications and open it. It runs in the menu bar. Install the background service with **Install and Start** on the
Daemon screen. This copies `dedupd` to `~/.dedupd/bin` and registers a launchd agent.

## Build and try

```sh
cargo build --release                 # the command: target/release/dedupd
target/release/dedupd adopt           # adopt the models the apps already hold
target/release/dedupd list            # the models in the library
target/release/dedupd status          # the daemon, the store and shared space
target/release/dedupd daemon install  # run the daemon as a login service
target/release/dedupd pull bartowski/SmolLM2-135M-Instruct-GGUF:Q4_K_M --for ollama,bionic
```

The macOS app needs Xcode and `brew install xcodegen swiftlint just`:

```sh
just app-run                          # build the app and start it in the menu bar
```

## Documentation

- [How it works](docs/how-it-works.md): architecture, requirements, the store, clones, placement, the archives.
- [The macOS app](docs/app.md): the screens, with pictures.
- [The command line](docs/command-line.md): command reference and settings.
- [Apps and formats](docs/apps.md): compatibility per application and format, cost in disk space, limitations.
- [Safety](docs/safety.md): safety checks, findings, override, ClamAV scanning and limits.
- [Development](docs/development.md): building, testing and code layout.
- [Roadmap](docs/roadmap.md): available features and planned work: ModelScope models with access terms, Linux with
  NVIDIA GPUs.

## Licence

[MIT](LICENSE). Copyright © 2026 Descoped.
