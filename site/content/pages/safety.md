---
title: "Safety"
description: "How dedupd checks a Hugging Face model before and after download, what happens when it finds something, and what the checks cannot detect."
headline: "Every download is checked before your apps get it"
lead: "Anyone can upload a model to Hugging Face, and some model files can run code on your Mac. dedupd checks a model before it downloads the weights, and again before it reaches Ollama, LM Studio or MLX."
order: 1
---

## What dedupd checks

- **File names.** Executables, installers and libraries don't belong in a model. Pickle files, scripts and archives are flagged, because they can run code.
- **GGUF and safetensors structure.** dedupd reads the header and finds data hidden after the last tensor, and files that aren't the format they claim to be.
- **Chat templates.** Templates run inside your inference engine. dedupd searches them for shell commands, sandbox escapes and injected instructions.
- **Hugging Face's own scan.** If Hugging Face has flagged a file in the download, dedupd uses that result too.
- **Checksums.** Every downloaded file must match the checksum Hugging Face publishes.

dedupd never runs a model file to check it.

## What happens when a check fails

A serious finding, such as an executable or a template that runs a command, stops the job. The model is not added to any app, and dedupd shows you the file and the reason.

A minor finding, such as a pickle file or a web address in a template, is listed and the download continues.

You can override a stop, but only in the app and with your login password. Scripts, agents and the command line can't. An overridden download is stored without being added to any app.

## Add virus scanning with ClamAV

If you use ClamAV, dedupd can scan the code files, pickle files, archives and executables in a download before the model is activated. Install it with Homebrew, then select **Set Up** on the Daemon screen:

```sh
brew install clamav
```

dedupd keeps its own ClamAV settings and signatures, about 115 MB, and leaves yours alone. The scanner uses about 1.7 GB of memory while it runs and stops after ten idle minutes. Stored files are scanned again when new signatures arrive.

Scanning has been tested with ClamAV 1.5.5 from Cisco's package. The Homebrew build has not been tested yet.

## What dedupd can't detect

No findings doesn't mean a model is safe. These are not detected:

- harmful behaviour or backdoors trained into the weights
- malware that ClamAV has no signature for
- security holes in the app that loads the model
- a publisher pretending to be someone else

Models that were already in your apps are checked when you activate them in another app, not when dedupd first finds them.

## How to choose safer models

- Choose GGUF or safetensors over pickle files (`.bin`, `.pt`, `.ckpt`).
- Check the account name on Hugging Face before you download.
- Leave `trust_remote_code` off unless you have read the code.
- Run agents and tool-using models in a sandbox, away from your secrets.

The full list of checks and rules is in the [safety reference on GitHub](https://github.com/descoped/dedupd/blob/main/docs/safety.md).
