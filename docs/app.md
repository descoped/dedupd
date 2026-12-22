---
title: "The macOS app"
description: "The screens of the dedupd menu bar app: Library, Discover, Favorites, Downloads, Activity, Storage and Daemon."
---

# The macOS app

The app is the graphical interface of the dedupd daemon, available from the menu bar. Use it to find, download,
activate, archive, restore and delete models. The daemon stores the models and continues to run when the app is closed
or quit.

Requirements: macOS 26 on Apple silicon. The app is distributed as a notarised disk image on the
[releases page](https://github.com/descoped/dedupd/releases), and can be built from source with `just app-run`.

The screenshots on this page show sample data.

## The menu bar panel

The menu bar icon opens a panel with the daemon's state, the downloads in progress, the size of the store, how
much of it the apps share, and how many archives are attached.

Jobs that need attention are listed first, with the reason and the available actions. A job that was started from a
terminal with stored files only, and lacks some of them, offers **Fetch and Activate** or **Try Again Online**, which
download the missing files.

During the [safety check](safety.md) a job has the state Checking, and a finished job shows the result. A job stopped
by a forbidden finding has a red no-entry sign, names the file and the reason, and offers Cancel and Remove.

<img src="images/menu-panel.png" alt="The menu bar panel with a download in flight, three figures and a field for a model's address" width="340">

The field accepts a model's URL, its repository name or search words. Paste `https://huggingface.co/org/name`,
`hf.co/org/name`, `modelscope.cn/org/name` or `org/name` and press Return to open the model in Discover.

Only URLs on `huggingface.co`, `hf.co` and `modelscope.cn` are accepted, and only the repository name is read from
them. Other URLs are rejected and not sent anywhere:

<img src="images/menu-panel-refused.png" alt="The panel refusing an address that only looks like Hugging Face's" width="340">

## Library

The Library lists the models in the store with their [memory fit](#memory-fit), the site they are from, format, size,
the apps they are active in, and whether their files are verified against that site. The Source column shows Hugging
Face, ModelScope or, for a model pulled from Ollama's own library, Ollama library. A model with editions from both
sites shows the number of sources. The inspector shows the details of the selected model.

### Editions

A model is published in several *editions*: GGUF in several quantizations, MLX in 4-bit or 8-bit, by different
publishers. The Library shows one row for each model. When dedupd holds more than one repository of it, the row opens to
show them, and its inspector lists every edition with its size and the apps that have it. The **Group Editions** button
in the toolbar switches to one row for each repository.

Every action applies to one repository: activate, archive and delete an edition, not the model.

When one edition is complete in the store, fits this Mac and can be used by every app that runs the model, the inspector
names it and the space that deleting the other repositories would free. Nothing is deleted without your confirmation. A
repository that is in the Hugging Face or the ModelScope cache is never suggested for deletion, because tools ask for
it by name.

Two repositories are editions of one model when they state the same base model and have its name, apart from words for
the format and the quantization. A fine-tuned model, an adapter or a merge has a row of its own. A repository that does
not state its base model is grouped only with others of the same publisher and name.

### Actions

- **Activate** places the model in an app as clones. If small files such as a README are missing from the store, they
  are downloaded first.
- **Deactivate** removes the model from an app. The stored copy remains. In Ollama, a model is always removed as a
  whole, because Ollama requires all of its files.

An app that cannot run the model has no Activate button. Its row shows the reason, for example an Ollama version that
does not support the model's architecture.

In a narrow window, the table hides the Added, Source, Format, Size and Apps columns, in that order. Without the Source
column, models from other sites than Hugging Face are marked beside their name. The inspector shows the rest.

![The Library screen](images/library.png)

## Discover

Search Hugging Face or ModelScope, chosen in the Source menu, or paste a repository name or URL into the search field.
A ModelScope model opens by its URL or its name with the host (`modelscope.cn/org/name`). Each result shows its memory fit and
whether it is installed. Favorites are marked with a star. The inspector lists the model's variants with their sizes.
Download fetches one variant and activates it in the selected apps.

Results that are [editions](#editions) of one model share a row. It shows an edition that is installed or that runs on
this Mac, and opens to show the others in the results. The inspector lists further editions on Hugging Face.

For GGUF models, Discover shows one **Recommended** quantization: `Q4_K_M` if it fits, otherwise the nearest one that
does. Quantizations that are installed or downloading are also shown. The rest are under **Other versions**. If none is
recommended, the smallest is shown.

In a narrow window, the table hides the Likes and Params columns, then Downloads. The inspector shows all three.

### Memory fit

dedupd reads the Mac's chip, its memory and the share of memory macOS makes available to the GPU. It rates each model by
the size of its weights, its type, and the formats Bionic and Ollama support. Discover and the Library show the Mac and
the largest model size that fits above the list, and the rating of each model under **Runs here**:

| Runs here | Row | Meaning |
|---|---|---|
| **Bionic · Ollama** | green | These apps support the model, and the weights are within the fit limit, by default 80 % of the memory available to the GPU |
| **Tight** | orange | The weights fit, with little memory left for the context |
| **Too large** | red | The weights exceed the memory available to the GPU, or the limit you set. The model can still be downloaded |
| **Unsupported** | red | Bionic and Ollama are not known to run this type of model, such as image, video or speech models. It can still be placed in the cache of its source (Hugging Face or ModelScope) |
| **Needs GGUF/MLX** | none | Neither app supports this format, such as plain safetensors. Look for a GGUF or MLX edition |
| **Add-on only** | none | An adapter or a draft model, which is used together with another model |
| **Open to check** | none | A search result without a reliable size. Open it to rate its downloads by file size |

The tooltip shows the reason for a rating. **Only what runs here** hides all other models. The row also reports
insufficient disk space for the remaining download.

The rating is an estimate from file sizes and metadata. dedupd does not load the model and does not know which
architectures an app version supports. Search results are rated by parameter count, because they have no file sizes.
The model type is the task stated on Hugging Face, or the architecture of a GGUF file without one. A model of unknown
type is rated by format and size only.

Under Settings, **This Mac** sets the row colours and the two limits, in percent of the memory available to the GPU:
80 % for models that fit and 100 % for tight models by default. The daemon stores the limits, so they also apply to
the command line. The Daemon screen and `dedupd apps` show the detected hardware.

### Estimated memory use

The inspector shows the estimated memory use of a model and of each download: the size of the weights plus 25 % for the
context. A long context requires more.

![The Discover screen](images/discover.png)

## Favorites

The star in the inspector of Discover and the Library adds a model to the favorites. This screen lists the favorites
with their source and the same details as Discover.

If a Hugging Face token is available, from `hf auth login` or `HF_TOKEN`, the models liked by that account are added.
dedupd reads the likes once an hour, when the token changes, and with **Sync Now**. It cannot add likes on Hugging
Face, because Hugging Face does not allow it for programs.

A liked model that you unstar stays removed. A model that is no longer liked on Hugging Face is removed, unless you
starred it in dedupd. Without a token, the last known likes remain.

Favorites are stored in `~/.dedupd/favorites.json`. If the file cannot be read, dedupd renames it to
`favorites.unreadable.json` before it writes a new one.

## Downloads

The download queue is persistent and continues after a restart of the daemon. Downloads can be paused, resumed, retried,
prioritized and cancelled, except during the short activation step. Cancelled and finished downloads can be removed from
the list.

The figures at the top show the request budget Hugging Face allows. dedupd adjusts its rate to the limits the source
reports. A download that requires action, such as a gated model whose terms have not been accepted, states what is
required. If an app cannot use a downloaded model, the download names the app and the reason.

This screen lists only jobs that download files. Activations of stored models are listed under Activity.

![The Downloads screen](images/downloads.png)

## Activity

Activity lists activations, deactivations, archive and restore operations, newest first, with their results. Entries
include the bytes moved and the reason for a failure. The sidebar shows the number of new failures.

Running operations are shown at the top with progress, speed and remaining time. Double-click an entry to open the model
in the Library. Operations from the command line are included. The history is stored in `~/.dedupd/activity.jsonl`.

## Storage

This screen shows the stores, the archives and the disk space saved by clones.

### Stores

Each store is listed with its name, folder, contents and the apps it serves, which are the apps with folders on the same
volume. The primary store is in dedupd's home and cannot be removed.

**Add Store…** adds a store on another disk, for example an external SSD that holds Ollama's folder. The disk must be
attached, use APFS and have no store yet. dedupd creates a folder named `dedupd` on it. The context menu renames the
store, shows it in the Finder or removes it from the list. Removing a store deletes no files.

### Archives

Each archive is listed with its name, folder, contents and whether its disk is attached. **Add Archive…** adds a disk or
folder. One archive can be the backup archive, which receives a copy of every download. The context menu renames an
archive, makes it the backup archive, shows it in the Finder or removes it from the list. Removing an archive deletes no
files.

An archive on the same disk as the store is marked, because it does not protect against a disk failure. A store and an
archive cannot share a folder.

### Maintenance

**Clean up** lists stored files that are no longer referenced and removes them after confirmation. **Check the store**
verifies the sha256 of every stored file. Files that exist only in an archive whose disk is detached are reported as not
checked, not as missing.

![The Storage screen](images/storage.png)

## Archiving a model

**Archive…** moves a model from the internal disk to an archive. If several archives are attached, you choose one. The
app shows the planned changes and requires confirmation. Files are removed only after every copy in the archive has
been verified.

![The confirmation before a model is archived](images/archive.png)

**Restore** copies the model back from any attached archive that contains it. If several stores are attached, you choose
one. A model cannot be activated or deactivated while it is being archived or restored. The inspector lists the archives
that contain a copy.

## Stores on several disks

A clone cannot span volumes, so an app receives models from the store on the volume of its folder. A download goes to
the store that serves all selected apps, otherwise to the primary store.

If the model is in another store, **Activate** shows the size to copy and requires confirmation. The existing copy
remains. If the volume has no store, Activate is not available, and the Library refers to Storage to add one.

## Deleting a model

**Delete…** permanently removes a model from every app, the Library, every store and every attached archive. It is
available in the Library's inspector and in the context menu of the Library, Discover and Favorites. The app lists the
affected files and requires confirmation. Deletion cannot be undone.

- Files that another model uses are kept.
- Copies in a detached archive remain until you run Clean up with its disk attached. The list names the archive.
- If a file in an app cannot be removed safely, nothing is deleted.
- A model with an unfinished job cannot be deleted.

## Context menus

The context menu of a row contains the actions available for it:

| Screen | Menu |
|---|---|
| Library | Activate, Deactivate, Archive or Restore, Check Hugging Face, favorite, Show in Discover, Delete |
| Discover and Favorites | Download Recommended, or Show in Library and Delete for a model dedupd has; favorite |
| Downloads | Pause, Continue, Retry, Cancel or Remove, as the job allows; Show in Library once done; Show in Discover |
| Activity | Show in Library for a model dedupd has; Show in Discover |

Every model menu can also copy the name and open the model's page on the site it is from. Files in the Library's
inspector can be shown in the Finder.

## Daemon

Install, update, start, stop and uninstall the background service, and edit the settings in `~/.dedupd/config.toml`.

![The Daemon screen](images/daemon.png)

The **Virus scanner** card shows whether ClamAV is installed. **Set Up** creates a separate configuration for dedupd and
downloads the signatures, about 115 MB. After setup, the card shows the date of the signatures and offers **Update
Signatures**. dedupd does not install ClamAV. See [Safety](safety.md#clamav-scanning).

If no daemon is running, the app offers to install the bundled one. Existing models are not affected. If the running
daemon is a different build than the app, the app offers **Update**.

![The app without a daemon, offering to install it](images/install.png)

## Updates

The app checks for updates once a day and installs a new version only after you confirm. **Check for Updates…** in the
app menu checks immediately. The daily check can be turned off under Settings, Updates.

The update feed and every update are signed, and the app verifies the signatures. A check sends the app's version to
GitHub and no information about the Mac.

After an update, the app updates the installed daemon to the same version. It waits for a running archive or restore
operation, and downloads continue after the restart. Debug builds do not check for updates.

## Terminal command

Under Settings, General, **Command line** installs `dedupd` as a link in `~/.local/bin` to the program inside the app,
and removes it. The setting is available when the app is in `/Applications`. See [the command
line](command-line.md#tools).
