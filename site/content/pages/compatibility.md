---
title: "Compatibility"
description: "Apps and model formats supported by dedupd on macOS: Ollama, LM Studio, Bionic, MLX, llama.cpp and huggingface_hub, with GGUF, MLX and safetensors."
headline: "Supported apps and model formats"
lead: "dedupd writes models to the folders that Ollama, LM Studio, Bionic and the Hugging Face cache read. The apps need no plug-in and no configuration."
order: 2
---

## Formats by app

| App | GGUF | MLX | Safetensors |
|---|---|---|---|
| Ollama | Yes | 4-bit and 8-bit | No |
| LM Studio and Bionic | Yes | Yes | No |
| `mlx_lm` | – | Yes | – |
| llama.cpp | Yes | – | – |
| `hf` and `huggingface_hub` | Yes | Yes | Yes |

LM Studio and Bionic read the same models folder. `mlx_lm`, llama.cpp and `huggingface_hub` read the Hugging Face cache. One activation per folder is enough.

Tested with Ollama 0.40.16 and Bionic 1.2.0. The app shows when your installed version is untested.

## MLX models in Ollama

Ollama can't pull MLX models from Hugging Face, and `ollama create` writes a second full copy of the weights. dedupd clones the weights files and rewrites the safetensors index in the clone, so Ollama can load them. A 16 GB model used about 110 MB of additional disk space.

- Supported: 4-bit and 8-bit MLX models with an architecture that Ollama implements.
- If Ollama rejects the architecture, dedupd shows Ollama's error. The model remains available to the other apps.
- The file layout is not documented by Ollama and can change in a later version.

## Requirements

- macOS 26 or later
- Apple silicon
- APFS, the default file system on macOS
- For models on an external disk: APFS on that disk and a dedupd store on it, because clones can't cross volumes

## Limitations

- Ollama can't load GGUF models that are split into several files.
- GGUF and MLX editions of a model are different files and share no disk space.
- Models are downloaded from Hugging Face and ModelScope. Models from Ollama's own library cannot be downloaded or shared.
- ModelScope models are not placed in the Hugging Face cache, and ModelScope models that need a login or accepted terms are not supported.
- Image, video and speech models can be stored in the Hugging Face cache, but not activated in Ollama, LM Studio or Bionic.
