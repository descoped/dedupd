# dedupd

**dedupd** /diːˈduːpt/, pronounced *deduped*.

One copy of each AI model on disk, shared by every app that runs it.

![The Library screen of the dedupd app: five models, the apps each one is in, and one model in full](docs/images/library.png)

Ollama, Bionic and LM Studio, the MLX tools, llama.cpp and `huggingface_hub` clients each keep their own copy of a
model in their own folder. A model used by several apps is therefore stored several times.

dedupd is a daemon that keeps each model file once, in a content-addressed store, and gives every app a *clone* of
it. To the app a clone is an ordinary file in the expected place; on disk it shares its blocks with the stored file
and takes no additional space. dedupd also acts as a local endpoint for Hugging Face tools and Ollama, and comes
with a command line and a macOS app.

## Features

- **One download for every app.** `dedupd pull org/repo:Q4_K_M --for ollama,bionic` downloads a model once and
  activates it in both apps as clones.
- **Adoption of existing models.** Models the apps already hold are taken into the store without changing the apps'
  files. Duplicate copies are then replaced by clones, which frees their space.
- **A store, not a cache.** Downloaded models are kept and verified against their sha256. They remain available when
  Hugging Face is unreachable or a model is removed there.
- **A local endpoint.** Hugging Face tools and Ollama can download through the daemon, which answers from the store
  and fetches what it does not have.
- **App profiles.** For each app, dedupd knows which formats it takes, by which method and at what cost in disk
  space, and states this before a model is activated.
- **What fits your Mac.** Every model in Discover and the Library says whether it runs on this Mac and in which app,
  judged by the memory the GPU may use and by what Bionic and Ollama take. See
  [the app](docs/app.md#what-fits-this-mac).
- **A look before the download.** The names of a model's files, the layout of its GGUF and safetensors files and its
  chat template are checked before the weights are fetched. A model with a finding that no ordinary model has is not
  downloaded. See [safety](docs/safety.md).
- **An optional virus scanner.** With ClamAV installed, dedupd checks the files that can hold code after they are
  stored and before any app gets the model, with its own settings and signatures, and runs it only while a scan needs
  it. A model it flags is kept out of every app. Nothing is installed by dedupd. See [safety](safety.md#the-virus-scanner).
- **A command in Terminal, and for language models.** `dedupd shell-command install` puts `dedupd` on your search path,
  and `dedupd docs` describes every command and option as a skill that an assistant such as Claude Code can read. See
  [the command line](command-line.md).
- **Archives.** Copies of models on other disks, each with a name. One archive can receive a copy of every stored
  file. A single model can be archived off the internal disk to the archive chosen, and restored later.
- **Explicit removal only.** Cleaning up, deactivating and archiving list what they would remove and act only on
  confirmation.

## Status

| | |
|---|---|
| Version | 0.7.0 |
| Platform | macOS 26 on Apple silicon |
| Apps | Ollama; Bionic and LM Studio; the Hugging Face cache (`hf`, `huggingface_hub`, `mlx_lm`, llama.cpp) |
| Model source | Hugging Face |
| Distribution | A notarised disk image of the app on the [releases page](https://github.com/descoped/dedupd/releases); the command and the daemon are inside it. Or built from source |
| Planned | A catalogue of model families and editions, ModelScope and the Ollama library as further sources, and Linux with NVIDIA GPUs. See the [roadmap](docs/roadmap.md) |

## Requirements

- macOS 26 on Apple silicon.
- A file system with copy-on-write file cloning. On macOS this is APFS.
- A dedupd store on each volume that holds applications' model directories. A clone cannot span volumes; the
  store in dedupd's home serves the internal disk, and a store can be added on another disk.

dedupd does not substitute symbolic links, hard links or copies when cloning is unavailable.

## Install

Download `dedupd-<version>.dmg` from the [releases page](https://github.com/descoped/dedupd/releases), drag Dedupd to
Applications and open it. It runs in the menu bar. Install the background service with the `dedupd` command the
app carries, which copies itself to `~/.dedupd/bin` and registers a launchd agent:

```sh
/Applications/Dedupd.app/Contents/Helpers/dedupd install
```

The Install button on the app's Daemon screen runs the same command; it has been tested only against a simulated
agent so far.

## Build and try

```sh
cargo build --release                 # the command: target/release/dedupd
target/release/dedupd adopt           # adopt the models the apps already hold
target/release/dedupd status          # store contents and shared space
target/release/dedupd install         # run the daemon as a login service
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
- [Safety](docs/safety.md): what is checked in a model before it is downloaded, and what cannot be detected.
- [Development](docs/development.md): building, testing and code layout.
- [Roadmap](docs/roadmap.md): what is available and what is planned: the catalogue, ModelScope, Linux with NVIDIA GPUs.

## Licence

[MIT](LICENSE). Copyright © 2026 Descoped.
