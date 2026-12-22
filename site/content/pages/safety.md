---
title: "Safety"
description: "The checks dedupd runs on models from Hugging Face and ModelScope before and after download: file types, GGUF and safetensors headers, chat templates, scan results, checksums and ClamAV."
headline: "Model safety checks"
lead: "dedupd inspects a model before it downloads the weights, and inspects the stored files before it adds them to an app. A blocked model is not added to any app."
order: 1
---

## Checks

| Check | Blocks | Warns |
|---|---|---|
| File types | Executables, libraries, installers, Windows and macOS scripts | Pickle files, Python and shell scripts, archives |
| GGUF and safetensors | Data after or between the tensors, a `.gguf` file in another format | Truncated files, unreadable headers, unknown tensor types |
| Chat templates | `eval`, `os.popen` and shell commands in Jinja expressions, sandbox escapes such as `__globals__`, prompt injection | Web addresses, command names, long encoded data, unreadable templates |
| Hugging Face scan | Files listed as infected or unsafe | Files listed with another issue |
| Checksum | A file that differs from the published checksum. The download fails and can't be overridden | |

Before the download, dedupd requests only the header of each GGUF and safetensors file. It does not execute, unpickle or render any file.

Models from ModelScope get the same checks, except the scan results. dedupd reads those from Hugging Face only.

## Blocked models

A block before the download stops the job before any weights are transferred. A block after the download leaves the files in the store. In both cases dedupd shows the file and the reason.

A warning is shown on the job, and the download continues.

You can override a block in the app with your login password. The model is then stored but not added to an app. The command line has no override. The daemon accepts an override only with a signature from a key in the Mac's Secure Enclave, and each signature requires your login password.

## ClamAV scanning

dedupd uses your ClamAV installation to scan scripts, pickle files, archives and executables after the download. GGUF and safetensors files are not scanned.

```sh
brew install clamav
```

Then select Set Up under Virus scanner on the Daemon screen. dedupd creates its own configuration and downloads the signatures, about 115 MB. Your existing ClamAV configuration is not changed.

| Property | Value |
|---|---|
| Required version | ClamAV 1.4 or later |
| Tested version | 1.5.5, from Homebrew and from Cisco's package |
| Memory | About 1.7 GB while `clamd` runs. It stops after 10 idle minutes |
| Signature updates | Once a day |
| Rescans | Stored files are scanned again when new signatures are available |

## Not detected

A model without findings is not proven safe. The checks do not detect:

- backdoors and harmful behaviour trained into the weights
- malware without a ClamAV signature
- vulnerabilities in the software that loads the model
- a publisher that impersonates another

Models that were in an app before you installed dedupd are inspected when you activate them in another app.

## Recommendations

- Use GGUF or safetensors instead of pickle formats (`.bin`, `.pt`, `.ckpt`).
- Verify the publisher's account on Hugging Face or ModelScope.
- Keep `trust_remote_code` off unless you have read the code.
- Run agents and tool-calling models in a sandbox without access to credentials.

All rules are listed in the [safety reference](https://github.com/descoped/dedupd/blob/main/docs/safety.md) on GitHub.
