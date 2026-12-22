---
title: "Apps and formats"
description: "Compatibility of apps and model formats in dedupd: the placement method, the additional disk space and the known limitations."
---

# Apps and formats

Each application has a profile in `crates/dedupd-core/profiles/` that defines the formats it supports, the placement
method and the additional disk space. `dedupd apps` prints the profiles,
`dedupd show org/repo` prints each application's result for a stored model, and the app shows the same result next
to each Activate button.

## Compatibility

| Application | GGUF | MLX | Other formats |
|---|---|---|---|
| Ollama | Clone, no additional space | 4-bit and 8-bit: clone with rewritten index, a few megabytes | Not supported |
| Bionic and LM Studio | Clone, no additional space | Clone, no additional space | Not supported |
| Hugging Face cache (`hf`, `huggingface_hub`, `mlx_lm`, llama.cpp) | Clone, no additional space | Clone, no additional space | Clone, no additional space |
| ModelScope cache (`modelscope`, `mlx_lm`, vLLM) | Clone, no additional space | Clone, no additional space | Clone, no additional space |

Each cache takes only the models of its own site, because the tools ask it for no others: a model from Hugging Face
goes into the Hugging Face cache, a model from ModelScope into the [ModelScope cache](#the-modelscope-cache).

Each method records the application versions it was tested with (Ollama 0.40.16, Bionic 1.2.0). dedupd also
works with other versions, and reports that the method has not been tested with them.

### Model types

Format support alone is not sufficient. An image generation model can be published as GGUF, but Bionic and Ollama cannot
run it. Their profiles therefore list the supported model types: language models, including multimodal input, and
embedding models. dedupd does not activate other types in these apps. The caches accept every type. Draft
models for speculative decoding are not activated in Ollama.

## MLX models in Ollama

Ollama cannot pull an MLX repository from Hugging Face, and its own import writes a complete second copy of the
weights. dedupd avoids that copy. Each weights file is placed as a clone in which only the
index at the start of the file is rewritten to the tensor names Ollama expects; the tensor data is shared with the
store. A 16 GB model required about 110 MB of additional disk space.

Constraints:

- Ollama runs 4-bit and 8-bit MLX models. Other bit widths are refused, because Ollama imports them and then fails
  to load them.
- Ollama must be installed. dedupd queries its command line tool for the settings it would write for the model.
- Ollama supports a limited set of MLX architectures; Ollama 0.40.16 rejects DeepSeek V4, for example. dedupd detects
  this during activation. It records the rejection for that model and Ollama version in `~/.dedupd/refusals.json` and
  shows Ollama's reason. A different Ollama version is queried again. Nothing is written to Ollama's folder before
  Ollama has accepted the model, and the download stays in the store.
- The method relies on behaviour Ollama does not document. It was tested with Ollama 0.40.16.

## Limitations

- **Split GGUF files in Ollama.** Ollama cannot use a GGUF that is split into parts.
- **Bionic and LM Studio have no endpoint setting.** Their downloads cannot be routed through the daemon. dedupd
  covers them by placing models into their directory and by adopting what they download.
- **Single files over 50 GB through `huggingface_hub`.** The client refuses such a download over plain HTTP. Use
  `dedupd pull … --for hf`; the client then finds the file in its cache.
- **Editions do not share space.** GGUF, MLX and other editions of a model are different files.
- **File systems without copy-on-write cloning are not supported.** See the requirements in
  [How it works](how-it-works.md#requirements).

## Model sources

dedupd downloads from Hugging Face and from ModelScope (modelscope.cn). An organisation that does not allow ModelScope
can [package the app without it](development.md#packaging-without-modelscope).

A ModelScope model is named with its host in front, `modelscope.cn/org/name`, or by the address of its page:

```sh
dedupd pull modelscope.cn/Qwen/Qwen2.5-0.5B-Instruct-GGUF:Q2_K --for bionic,ollama
```

A file that both sources publish has the same sha256 and is stored once. The differences from a Hugging Face model:

- It is placed into the ModelScope cache instead of the Hugging Face cache.
- Bionic names a folder by `org/name` only. If it already holds the model of that name from the other source, the
  second one is not activated there.
- Models that require a login or accepted terms on ModelScope are not supported. No token is sent to ModelScope.
- Discover searches one source at a time, chosen in the Source menu. ModelScope lists at most 3,000 models for one
  search, and cannot list them by age.
- The daemon's endpoints for Hugging Face tools and Ollama serve Hugging Face models only.
- ModelScope's international site, modelscope.ai, is not supported.

### The ModelScope cache

ModelScope's own tools keep their models in `~/.cache/modelscope`. dedupd treats that folder as an application of its
own, named `modelscope` on the command line:

```sh
dedupd pull modelscope.cn/mlx-community/SmolLM-135M-Instruct-4bit --for modelscope
MLXLM_USE_MODELSCOPE=True mlx_lm.generate --model mlx-community/SmolLM-135M-Instruct-4bit --prompt "Hello"
```

- `modelscope` (Python and command line) and `mlx_lm` with `MLXLM_USE_MODELSCOPE=True` find an activated model and do
  not download it again. vLLM with `VLLM_USE_MODELSCOPE=True` uses the same cache; it has not been tested.
- A model that the tools download themselves is adopted, compared with ModelScope's list of files, and its duplicates
  are replaced with clones.
- The folders of older versions of the tools (`hub/models/`) are read too, and a model that is in one is completed
  there.
- If `MODELSCOPE_CACHE` names another folder, set the same folder in [`config.toml`](command-line.md#settings):
  the daemon does not see the variables of your shell.

The method was tested with `modelscope` 1.40.3 and `mlx_lm` 0.32.2.

### The Ollama library

Models that are published only in Ollama's own library, such as some speech models, cannot be downloaded or shared by
dedupd. Pull them with Ollama. dedupd stores what Ollama holds and can delete such a model, but does not archive it,
because it could not put it back into Ollama. The Ollama library is also on the [roadmap](roadmap.md) as a further source.
