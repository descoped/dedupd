---
title: "Safety"
description: "What dedupd checks in a model before it is downloaded, what it does with a model that fails the check, and what it cannot detect."
group: Guide
order: 5
---

# Safety

A model is a set of files from a source that anyone can publish to. dedupd looks at the files of a model before it
downloads the weights, and it does not download a model that fails the look. This page says what is checked, what
happens to a model that fails, and what is outside what dedupd can see.

## What is checked

The check reads names and headers. It never runs, unpickles or renders a file, and it reads no weights: a GGUF or
safetensors file is judged from its first bytes, which dedupd asks the source for before the download.

| What | How it is judged |
|---|---|
| Names of files | A program, library or installer in the repository (`.exe`, `.dll`, `.dylib`, `.so`, `.msi`, `.pkg`, scripts for Windows) is a finding. Scripts and code (`.py`, `.sh`), weights that load by running code (pickle: `.bin`, `.pt`, `.pth`, `.ckpt`, `.pkl`) and archives are findings of a lower level |
| GGUF layout | The header says where the data ends. Bytes after the last tensor, more than the padding the format allows, are room for something that is not the model. A file named `.gguf` that is not one, a file cut short and a type of tensor this version does not know are reported |
| Safetensors layout | The header's offsets must cover the data to the end of the file. Any byte after the last tensor is a finding, because the format's own loader refuses such a file |
| Chat templates | The template in a GGUF file's metadata, in `tokenizer_config.json`, `chat_template.json` and `chat_template.jinja`, and the template layer of an Ollama model, is searched as text and never rendered. What stands inside the template's own tags (`{{ }}` and `{% %}`, with their quoted strings left out) is what the template engine runs: a call such as `eval`, `os.popen` or a command's name there is forbidden. Names that the engine's attackers use to get out of a template (`__globals__`, `__class__` and a few more) are forbidden wherever they stand. What stands outside the tags is what the model reads, and some templates carry a system prompt of hundreds of kilobytes: there only a payload counts (an encoded PowerShell command, a download piped into a shell, an order to ignore earlier instructions), and the name of a command, or a web address, is a caution |

A finding has a level:

- **Forbidden**: a fact that no ordinary model has (bytes after the tensors, a program among the files, a template
  that runs a command). The model is not downloaded.
- **Caution**: a doubt, or something that could not be checked (code that a loader may run, pickle weights, a web
  address in a template, a layout that could not be read to the end). The finding is listed and the model is
  downloaded.

## Where it applies

- A download or an activation in the queue (the files that can hold code are also scanned when a virus scanner is
  there, after they are stored), whether it was asked for in the app or with `dedupd pull` and
  `dedupd activate`. A model that is already stored is judged from the store when it is activated.
- The Hugging Face Hub API on the local port: a file that fails the check is answered with HTTP 403 and the reason.
- The Ollama registry API on the local port: a layer that fails the check, and a manifest whose template layer
  fails it, are answered with HTTP 403 and the reason.

## Looks before and after the download, and Hugging Face's own scan

The files are looked at twice. The first look is before any weights are fetched (names, headers, chat templates).
The second is after the files are stored and before any app gets the model, when the virus scanner, if the owner has
one, can see the code files. The job keeps what each look covered and the app shows both in the **Safety check**
section of a download: the stage, how many files were judged, how many findings, and what was asked of others.

While a look runs, the job is in the state **Checking** and its line says which look it is: "Looking at the file names,
the layout of the files and the chat templates before the download", then, after the download, "Checking the stored
files: their layout and, with the virus scanner, the files that can hold code" (or "Looking at the stored files again"
when there is no scanner). A large file or the wait for newer signatures can make that take a while, and the job can
be paused or cancelled meanwhile. A finished job ends its line with how the check came out: "checked: no findings",
"checked with the virus scanner: no findings", or "checked: 2 findings to read". That is what the look covered and found,
never a statement that the model is safe. A job the check refused stops with the reason instead.

dedupd also asks Hugging Face for its own scan result of the revision (`securityRepoStatus`, one more request to the
Hub, not made offline) and respects it: a file of this download that Hugging Face lists with a virus or as unsafe is a
forbidden finding, and a file it lists with an issue of another kind is a caution. A file Hugging Face lists that this
download does not fetch is ignored. The answer is read defensively, because its shape is not documented. What is
said of it is only what it said: "Hugging Face's own scan lists no issue with these files" is Hugging Face's word,
an unfinished scan is told as unfinished, and a Hub that was not asked or gave no scan status is not mentioned.
Nothing says that a model is safe, and a missing signal is never taken as a good one. This reading is tested against
made-up answers; it has not been tried against an answer for a model that Hugging Face has flagged.

## What happens to a model that fails

The job stops before any weights are fetched and waits as **Needs attention**, with the reason in words. The app
shows a red no-entry sign on the job and in the menu bar panel, and offers Cancel and Remove; Try Again is not
offered, because it would be refused the same way. Nothing is stored.

## Downloading it anyway

The owner can choose to download such a model, in the app only. The job in Downloads and Activity offers a red
warning-triangle button (its tooltip says Download Anyway…; the job's right-click menu says it in words). The
menu bar panel does not offer it. Three steps stand between a click and the download, and none of
them can be passed by a key press:

1. A sheet lists what was found and offers a box: "I understand this model was flagged as dangerous". Each finding
   has its sentence (which file, and what is wrong with it), who found it (dedupd's own look before anything was run,
   Hugging Face's scan of the revision, or the virus scanner on this Mac with the name it gave the file) and what that
   kind of thing could do to the Mac. The last line describes the kind of danger, not what this file does: a finding
   is a reason for caution, not proof of an attack.
2. A second sheet asks for the model's name and for a sentence ("I accept the risk of contaminating this Mac") to be
   typed exactly, in two fields.
3. The system asks for the login password, or for Touch ID or an Apple Watch where the Mac has one (a Mac without Touch ID asks for the password). This is not `sudo` and needs no administrator rights.

The default button on both sheets is **Cancel**: Return and Enter cancel, Escape cancels, and Space cannot go on. The
buttons that go on stay off for five seconds after a sheet opens and until the box is ticked or both lines are typed;
Return in a text field submits nothing. The button that goes on is never the default one and is not where the previous
sheet's Cancel was. The sheets are drawn as a hazard notice (barrier stripes, a radiation sign behind the text) and
repeat that the model may contaminate the Mac.

The agreement is a signature made by a key kept in the Mac's Secure Enclave, which cannot leave the chip and
signs only after the authentication. The daemon keeps only the public half. It asks the app to sign a text that
names the job, the model, its commit, a digest of the forbidden findings and a time (valid for two minutes, used
once); it checks the signature before the job goes on. A signature for other findings, another job or another
model is refused, and a finding that was not in the signed list stops the job again. The first key is accepted
when it is first heard of (trust on first use): the app hands the daemon its public key as soon as it connects to
one that holds none, so the window in which another program that can read the control token could enroll its own
key first is the time between the daemon's first start and the app's first connection. After that, replacing the key
needs a signature by the old key over the old key, the time it was enrolled and the new key.

The command line has no flag that downloads or activates such a model, under any spelling (a test checks `--force`,
`--override`, `--anyway`, `--yes` and `--no-audit`), so a script or an agent cannot do it either. A model downloaded this way is stored and put into no app, whatever apps were asked for. Activating it is another
agreement with the same steps, asked for when the owner activates it, and nothing else activates it. The
command line, the Hub routes and the Ollama registry routes have no such option and keep refusing. Each agreement
is a line in Activity.

Not built: the sign on rows in the Library, Discover and Favorites (only the job shows the sign now).

## The virus scanner

dedupd does not include a virus scanner and installs none. When ClamAV is on this Mac (`brew install clamav`;
MacPorts and Cisco's own package are looked for too), dedupd can use it to check downloaded code. The owner sets it
up with one action, in the app (Daemon screen, **Virus scanner**, Set Up) or with `dedupd scanner update`; until
then no file is scanned and nothing is said about scanning.

- dedupd finds `clamd` and `freshclam` in the usual places, or in the folder `clamav_dir` of `config.toml` names. It
  runs a program only when it is a plain file of the owner's or the system's that no one else can write to, and
  when ClamAV says it is version 1.4 or newer. dedupd was tried with 1.5.
- The set-up writes dedupd's own `clamd.conf` and `freshclam.conf` into `<home>/scanners/clamav` and fetches the
  signatures (about 115 MB) into that folder with the owner's `freshclam`, from ClamAV's mirror,
  `database.clamav.net`. The owner's own ClamAV settings, signatures and services (`brew services`) are never read,
  changed or used, and nothing else is written outside dedupd's folder. The two copies of the signatures take
  disk space twice.
- `clamd` runs as a sidecar of the daemon, from the owner's program with dedupd's settings. It starts when a file
  is to be scanned and stops after ten minutes without work, because ClamAV keeps all its signatures in memory
  (about 1.7 GB while it runs). It listens on a Unix socket inside dedupd's folder, not on a port. The daemon
  fetches newer signatures about once a day after the set-up, and Update Signatures does it at once. A scan
  that finds the signatures a day old has newer ones fetched first and waits for them for up to two minutes, so a
  downloaded file is judged by the day's definitions; when the fetch fails or is slower, the scan goes on with the
  signatures it has, and the look records their date and says when they are more than a week old. When the
  daemon stops, so does `clamd`. Updating ClamAV itself is the owner's, with Homebrew.

What is sent to the scanner is the files that can hold code: scripts and other code files, pickle weights, archives
and programs. GGUF and safetensors weights are data and are not sent. The file goes to the scanner on its local
socket, and a copy is made in dedupd's `tmp` folder for the length of the scan.

- A file can only be scanned once it is stored, so the scan comes after the download and before the model is put
  into any app. A file the scanner knows as malware is a forbidden finding. The job stops as **Needs attention**
  ("Not activated"), the file stays in the store, and no app gets the model.
- The scanner's signatures change after a download. Each result is kept with the date of the signatures that
  made it (`scans.json` in dedupd's home folder), and the daemon scans again, a few files at a time, what older
  signatures called clean. A file that the scanner now knows is listed in Activity, with the model that holds it.
  dedupd does not deactivate or delete anything by itself; the owner decides.
- A file once found stays held against, also when the scanner is off or gone. It is let go when the scanner, with
  newer signatures, calls it clean (a signature that was withdrawn). To clear one by hand, remove its entry from
  `scans.json`; the file is scanned again the next time it is looked at.
- A scan that fails says nothing about the file and is tried again after 15 minutes. A file that is too large
  for the scanner (about 4 GB) is not offered again for a week, and is a caution ("was not scanned"), never a "clean".
- With no scanner, nothing is said about scanning. The Daemon screen says none is installed, and no file is ever
  shown as scanned or clean without a scanner and the date of its signatures. When the signatures are more than a
  week old the screen says so.
- Setting `virus_scanner = "off"` in `config.toml` stops dedupd from asking. `clamd_socket` names the socket of a
  `clamd` the owner runs; it is then asked and never started, stopped or updated by dedupd, and nothing is set up.

The finding, the set-up, the start and the stop are tested with stand-in programs, and with a real ClamAV 1.5.5
end to end: signatures from the mirror, a start, a file with the standard antivirus test string found, a clean file
passed, a stop. That run used Cisco's package from a scratch folder, not Homebrew's build; a Homebrew install and
other versions are untried. The set-up has not been run from a release build of the app. No other scanner is
supported yet.

Signature scanning finds known malware. It does not find a new one, and it does not find anything in weights. It is
one more check beside the others on this page, and Hugging Face runs its own scans on its side.

## What dedupd cannot detect

The check is about the container and the text around the weights. It does not find:

- behaviour that was trained into a model, a backdoor, or weights chosen to look harmless in one precision and not
  in another. These are not visible in the files, and no scanner can show their absence;
- code that a runtime can be made to run by a flaw in the runtime. Keep the apps up to date;
- a model that is what it says it is but was published by someone other than the publisher you meant. Check the
  name of the account.

Hugging Face scans repositories too, and shows the result on the repository's page. The two checks are separate.

## Using models safely

- Run a model that can use tools, run commands or read files in a sandbox the operating system enforces, with no
  secrets in reach and the network off unless it is needed. The model's own refusals are not a control.
- Prefer safetensors and GGUF files to pickle files.
- Do not set a loader's `trust_remote_code` for a model whose code you have not read.
- Treat the text a model produces as untrusted before pasting it into a terminal.

## Who may call the daemon

The control API, which the app and the command line use, can change settings (including where files are fetched
from, and so where the Hugging Face token is sent), remove models and start downloads. It therefore asks every caller
for a token. The daemon makes a new random token each time it starts and writes it to `control-token` in its home
folder, readable by its owner only; the app and the command line read it for each call and send it in the
`x-dedupd-token` header. A call without it, or with another, is answered 401 before anything else is done.

A new token at each start means that a program which takes the daemon's port while the daemon is stopped receives, at
most, a token that no daemon accepts. The token protects against other users' programs and against apps that cannot
read the owner's home folder. A program that runs as the owner can read the file and call the API; dedupd does not
defend against that. The routes that other apps use (the Hugging Face API and the Ollama registry on the same port)
ask for no token, since those apps cannot send one. `localhost` as the daemon's address is held and asked as `127.0.0.1`,
because the name may resolve to `[::1]` first, where another user's program could listen.

dedupd's own folder (`~/.dedupd`, or the home named) is made readable by its owner only when the store is opened: it
holds the history of what was activated, the favorites and the database, which are nobody else's on a Mac with other
accounts. The stored model files keep their own modes, since the apps' clones share them.

If the app shows that the daemon does not take it, stop the daemon and start it again on the Daemon screen. A trial
against a daemon on another home folder needs that home named (`-daemonHome`; `just app-live` takes it as its second
argument).

## Hostile input

The readers of GGUF and safetensors headers, and the template search, are written for input made to break them:
every count and length is bounded before anything is allocated, sizes are summed with checked arithmetic, and a
header is read to a fixed limit. Tests run them on thousands of damaged copies of valid files. The readers were also run on 583 real files from 204
popular repositories (GGUF and safetensors headers by a ranged read, `tokenizer_config.json` and template files):
569 had no finding, 9 a caution (a web address in a template, a tensor type newer than the table), 5 could not be
looked at (gated models, which need a token). A coverage-guided fuzz run is planned before a release.
