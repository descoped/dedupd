---
title: "Safety"
description: "How dedupd checks a Hugging Face model before and after download, what happens when it finds something, and what the checks cannot detect."
headline: "How dedupd checks downloaded models"
lead: "Pickle files, scripts and chat templates can run code on your Mac. dedupd inspects a model before it downloads the weights, and again before it adds the model to an app."
order: 1
---

## What dedupd checks

- **File names.** Executables, installers and libraries block the download. Pickle files, scripts and archives are listed as warnings, because they can run code.
- **GGUF and safetensors structure.** dedupd parses the header and detects data after the last tensor, and files with an invalid header.
- **Chat templates.** The inference engine executes these Jinja templates. dedupd searches them for shell commands, sandbox escapes and injected instructions.
- **Hugging Face's own scan.** dedupd reads the scan results of Hugging Face. A file listed there as unsafe or infected blocks the download.
- **Checksums.** Every downloaded file must match the checksum Hugging Face publishes.

dedupd reads the files. It never executes, unpickles or renders them.

## What happens when a check fails

A serious finding, such as an executable or a template that runs a command, stops the job. The model is not added to any app, and dedupd shows you the file and the reason.

A minor finding, such as a pickle file or a web address in a template, is listed and the download continues.

You can override a stop, but only in the app and with your login password. Scripts, agents and the command line can't. An overridden download is stored without being added to any app.

## Add virus scanning with ClamAV

With ClamAV set up, dedupd scans the code files, pickle files, archives and executables in a download before the model is activated. Install it with Homebrew, then select **Set Up** on the Daemon screen:

```sh
brew install clamav
```

dedupd keeps its own ClamAV settings and signatures, about 115 MB, and does not change your own ClamAV configuration. The scanner uses about 1.7 GB of memory while it runs and stops after ten idle minutes. Stored files are scanned again when new signatures arrive.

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
