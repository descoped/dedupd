---
title: "Compatibility"
description: "Apps, model formats and model sources supported by dedupd on macOS: Ollama, LM Studio, Bionic, MLX and llama.cpp, GGUF, MLX and safetensors, Hugging Face and ModelScope."
headline: "Supported apps and model formats"
lead: "dedupd writes models to the folders that Ollama, LM Studio and Bionic read, and to the Hugging Face and ModelScope caches. The apps need no plug-in and no configuration."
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
| `modelscope` | Yes | Yes | Yes |

LM Studio and Bionic read the same models folder. `mlx_lm`, llama.cpp and `huggingface_hub` read the Hugging Face cache. `modelscope` reads the ModelScope cache, and so does `mlx_lm` when `MLXLM_USE_MODELSCOPE=True` is set. One activation per folder is enough.

Tested with Ollama 0.40.16, Bionic 1.2.0, `modelscope` 1.40.3 and `mlx_lm` 0.32.2. The app shows when your installed version is untested.

## Model sources

| Function | Hugging Face | ModelScope |
|---|---|---|
| Search in Discover, or open a model by URL | Yes | Yes |
| Download, archive, restore and delete | Yes | Yes |
| Activate in Ollama, LM Studio and Bionic | Yes | Yes |
| Activate in the Hugging Face cache | Yes | No |
| Activate in the ModelScope cache | No | Yes |
| Models that need a login or accepted terms | Yes | No |
| Scan results of the site in the safety check | Yes | No |
| Import of your likes to Favorites | Yes | No |
| Downloads of other tools through the local endpoint | Yes | No |

ModelScope is modelscope.cn. The international site, modelscope.ai, is not supported. dedupd sends no account and no token to ModelScope.

Loading a ModelScope model in LM Studio or Bionic is untested. vLLM can read the ModelScope cache; dedupd has not been tested with it.

An organization that does not allow ModelScope can [package the app without it](https://github.com/descoped/dedupd/blob/main/docs/development.md#packaging-without-modelscope).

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
- Models from Ollama's own library can't be downloaded or shared.
- LM Studio and Bionic name a folder by organization and model only. If the folder already holds the model from Hugging Face, the ModelScope copy is not activated there, and the reverse.
- Image, video and speech models can be stored in the Hugging Face or ModelScope cache, but not activated in Ollama, LM Studio or Bionic.
