---
title: "Compatibility"
description: "The apps and model formats dedupd supports on a Mac: Ollama, LM Studio, Bionic, MLX, llama.cpp and Hugging Face tools, with GGUF, MLX and safetensors."
headline: "Supported apps and model formats"
lead: "dedupd works with Ollama, LM Studio, Bionic, MLX, llama.cpp and Hugging Face tools. A downloaded model can be used in every app that supports its format, without plug-ins or changed settings."
order: 2
---

## Formats by app

| App | GGUF | MLX | Safetensors |
|---|---|---|---|
| Ollama | Yes | 4-bit and 8-bit | No |
| LM Studio and Bionic | Yes | Yes | No |
| MLX tools (`mlx_lm`) | – | Yes | – |
| llama.cpp | Yes | – | – |
| `hf` and `huggingface_hub` | Yes | Yes | Yes |

MLX tools, llama.cpp and Hugging Face tools share the Hugging Face cache, so activating a model there makes it available to all of them.

dedupd was tested with Ollama 0.40.16 and Bionic 1.2.0. Other versions aren't blocked, and the app tells you when yours hasn't been tested.

## MLX models in Ollama

Ollama can't download MLX models from Hugging Face, and importing one writes a second full copy. dedupd adds 4-bit and 8-bit MLX models to Ollama without that copy. A 16 GB model took about 110 MB of extra space.

Ollama only runs the MLX architectures it knows. If it rejects a model, dedupd shows you Ollama's reason and keeps the download for your other apps.

This relies on behaviour Ollama doesn't document, so a future Ollama version may need a dedupd update.

## Mac requirements

- macOS 26 or later on Apple silicon.
- An APFS disk, which is the standard on every Mac. APFS clones share disk blocks between files.
- External disks need APFS and a dedupd store of their own, because clones can't cross volumes.

## What doesn't work

- Ollama can't use a GGUF model that is split into several files.
- GGUF and MLX versions of the same model are different files, so they don't share space.
- Models that exist only in Ollama's own library can't be shared. Hugging Face is the only source today.
- Image, video and speech models can be stored for Hugging Face tools, but not added to Ollama, LM Studio or Bionic.
