---
title: "Safety"
description: "The safety checks dedupd runs on a model before and after download, how findings are handled, the optional ClamAV scan, and the limits of the checks."
---

# Safety

Model repositories contain files from publishers dedupd cannot vouch for. dedupd inspects a model before it downloads
the weights and again before it activates the model in an app. This page describes the checks, the handling of
findings and the limits.

## Check stages

| Stage | What is checked |
|---|---|
| Pre-download inspection | File names, GGUF and safetensors headers, chat templates, and Hugging Face's scan status |
| Download | The checksum of every file |
| Post-download inspection | The stored files, with the same inspection, and a ClamAV scan if [configured](#clamav-scanning) |

The inspection never executes, unpickles or renders a file, and it does not read the weights. Before the download,
dedupd requests only the first bytes of each GGUF and safetensors file, which contain the header.

During an inspection the job has the state **Checking**. It can be paused or cancelled. The **Safety check** section of
a download shows, for each stage, the number of files inspected, the findings and the scanners consulted.

## Findings

| Level | Meaning | Effect |
|---|---|---|
| Forbidden | A property that ordinary models do not have | The job stops and the model is not activated |
| Caution | A potential risk, or content that could not be inspected | The finding is listed and the job continues |

### File names

- **Forbidden**: executables, libraries and installers, such as `.exe`, `.dll`, `.dylib`, `.so`, `.msi` and `.pkg`,
  Windows scripts, and scripts that macOS runs with a double click (`.command`, `.scpt`, `.terminal`, `.workflow`).
- **Caution**: other scripts and code (`.py`, `.sh`), archives, and pickle formats (`.bin`, `.pt`, `.pth`, `.ckpt`,
  `.pkl`), which can execute code when loaded.

### GGUF and safetensors headers

- **Forbidden**: data after the last tensor or between two tensors (in GGUF, beyond the padding the format allows; in
  safetensors, any byte), and a `.gguf` file that is not in GGUF format.
- **Caution**: a truncated file, GGUF padding of 4 KB or more, an unknown tensor type, and a header that cannot be parsed.

### Chat templates

dedupd searches the templates in GGUF metadata, `tokenizer_config.json`, `processor_config.json`,
`chat_template.json` and every `.jinja` file, and the template and system prompt that Hugging Face gives Ollama for a
GGUF model. Those two are checked before the download and again before the model is placed into Ollama.

- **Forbidden**: calls such as `eval` or `os.popen`, or shell commands, inside template expressions (`{{ }}` and
  `{% %}`).
- **Forbidden**: Python attributes used to escape the template sandbox, such as `__globals__` and `__class__`, anywhere
  in the template.
- **Forbidden**: payloads in the text outside template expressions, such as an encoded PowerShell command, a download
  piped to a shell, or an instruction to ignore earlier instructions.
- **Caution**: command names and web addresses in the text outside template expressions, long encoded data, a sentence
  that warns of such an instruction, and a template that could not be read or is longer than 1 MB.

### Hugging Face scan status

dedupd requests the scan status of the revision from Hugging Face, unless it works offline. For a model from ModelScope
this check is not made; all other checks apply.

- **Forbidden**: a file in the download that Hugging Face lists as infected or unsafe.
- **Caution**: a file in the download that Hugging Face lists with another issue.

A missing or incomplete scan status is never reported as a clean result. The format of the scan status is not
documented by Hugging Face. dedupd's parser is tested with constructed responses, not with a response for a model that
Hugging Face has flagged.

## Enforcement

| Path | Behaviour on a forbidden finding |
|---|---|
| Download or activation, from the app or the command line | The job stops with the state **Needs attention** and shows the reason |
| Hugging Face Hub API on the local port | HTTP 403 with the reason |
| Ollama registry API on the local port | HTTP 403 with the reason, for a layer or for a manifest with a forbidden template |

If the pre-download inspection stops a job, no weights are downloaded. If the post-download inspection stops it, the
files remain in the store and the model is not activated. The job offers Cancel and Remove. Try Again is not
available, because the revision is pinned and the result would be the same.

## Override

You can override a forbidden finding in the macOS app only. **Download Anyway…** is available on the job in Downloads
and Activity, and requires three steps:

1. Review the findings, their source and their risk, and confirm that you understand the model was flagged.
2. Type the model's name and the confirmation sentence.
3. Authenticate with your login password. Administrator rights are not required.

Cancel is the default button in each sheet. A model downloaded with an override is stored but not activated.
Activation requires a separate override. Both are recorded in Activity.

There is no override in the command line, the Hub API or the Ollama registry API, so a script or an agent cannot
bypass a finding.

### Authorization

The app signs each override with a P-256 key in the Secure Enclave, which requires user authentication for every
signature. The daemon stores only the public key and verifies the signature.

A signature covers the action, the job, the model, the commit and a digest of the forbidden findings. It is valid for
two minutes and can be used once. A new forbidden finding stops the job again.

The daemon accepts the first public key it receives (trust on first use). Until the app has connected for the first
time, another program that can read the [control API token](how-it-works.md#control-api-token) could register its own
key. Replacing a registered key requires a signature from the old key.

## ClamAV scanning

dedupd can use a ClamAV installation on the Mac to scan downloaded files. dedupd does not include or install ClamAV.
Without it, no files are scanned and no scan result is shown.

### Setup

1. Install ClamAV 1.4 or later, for example with `brew install clamav`.
2. Select **Set Up** under **Virus scanner** on the Daemon screen, or run `dedupd scanner update`.

dedupd searches the default locations of Homebrew, MacPorts and Cisco's package. It runs `clamd` and `freshclam` only
if they are regular files owned by you or by root and not writable by other users.

Setup writes a separate configuration to `<home>/scanners/clamav` and downloads the signatures there, about 115 MB from
`database.clamav.net`. Your existing ClamAV configuration, signatures and services are not read or changed.

### Scanned files

ClamAV scans scripts and other code, pickle files, archives and executables. GGUF and safetensors files are not
scanned. The scan runs after the download, because the files must be stored first. dedupd creates a temporary copy of
the file in its `tmp` folder during the scan.

| Result | Effect |
|---|---|
| Malware detected | Forbidden finding. The file stays in the store and the model is not activated |
| Scan failed | Caution: the file was not scanned. The scan is retried after 15 minutes |
| File beyond a limit of ClamAV: larger than about 2 GB, or packed too deep in archives | Caution: the file was not scanned in full |

### Process and signatures

- `clamd` starts when a scan is needed and stops after ten minutes without work, or when the daemon stops. It uses about
  1.7 GB of memory while running.
- `clamd` listens on a Unix socket in dedupd's folder and opens no network port.
- The daemon updates the signatures about once a day. A scan with signatures older than a day waits up to two minutes
  for an update, then continues with the available signatures.
- Signatures older than a week are reported as outdated.

### Rescans

dedupd stores each result with the date of the signatures in `scans.json`, and rescans stored files when newer
signatures are available. A new detection is listed in Activity. dedupd does not deactivate or delete the model
automatically.

Detections persist until a newer signature set clears the file, also when scanning is turned off. To clear a detection
manually, remove its entry from `scans.json`.

### Configuration

| Setting in `config.toml` | Effect |
|---|---|
| `virus_scanner = "off"` | Disables scanning |
| `clamav_dir` | The folder that contains `clamd` and `freshclam` |
| `clamd_socket` | The socket of a `clamd` you run yourself. dedupd does not start, stop or update it, or change its settings. Set `AlertExceedsMax yes` in its configuration: without it, `clamd` answers "OK" for a file it read only in part (by default, one larger than 100 MB), and dedupd counts the file as scanned |

### Tested configuration

Scanning has been tested end to end with ClamAV 1.5.5 from Homebrew and from Cisco's package. Other versions, and
setup from a release build of the app, have not been tested. Other scanners are not supported.

## Limits

The checks cover file formats, metadata and known malware. They do not detect:

- backdoors or harmful behaviour trained into the weights, including behaviour that appears only at some
  quantizations;
- malware that ClamAV has no signature for;
- vulnerabilities in the software that loads the model;
- impersonation of a publisher. Verify the account name on the site the model is from.

A check without findings does not prove that a model is safe.

## Recommendations

- Prefer GGUF and safetensors to pickle formats.
- Do not enable `trust_remote_code` for a model whose code you have not reviewed.
- Run models that can use tools, execute commands or read files in a sandbox enforced by the operating system, without
  access to secrets, and with network access only if required.
- Review model output before you run it in a terminal.
- Keep the apps that load models up to date.
