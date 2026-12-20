---
title: "The macOS app"
description: "The screens of the dedupd menu bar app: Library, Discover, Favorites, Downloads, Activity, Storage and Daemon."
group: Guide
order: 2
---

# The macOS app

The app is a menu bar app for the dedupd daemon. It shows what the daemon holds and is used to find, download,
activate, archive, restore and delete models. The app holds no model data: everything it shows comes from the daemon, and
the daemon continues to run when the app is closed or quit.

Requirements: macOS 26 on Apple silicon. The app is distributed as a notarised disk image on the
[releases page](https://github.com/descoped/dedupd/releases), and can be built from source with `just app-run`.

The pictures on this page were taken with sample data.

## The menu bar panel

The menu bar icon opens a panel with the daemon's state, the downloads in progress, the size of the store, how
much of it the apps share, and how many archives are attached.

A download or an activation that stopped and waits for the owner is listed first, with the reason in words and buttons
for what can be done. One that stopped because it was asked, from a terminal, to use only what is kept offers **Fetch
and Activate** (**Try Again Online** for a download): the app asks again without that limit, so dedupd can fetch the
missing files from Hugging Face, and the stopped job is removed. A plain **Try Again** is not offered there, because
it would stop the same way. The other buttons are the ones the Downloads and Activity screens have.

While the safety check runs, a download or an activation shows the state Checking and says what is being looked at;
when it is done, its line ends with how the check came out (see [safety](safety.md#looks-before-and-after-the-download-and-hugging-faces-own-scan)).

A download that the [safety check](safety.md) refused before it fetched any weights has a red no-entry sign and says
which file and why. It offers Cancel and Remove and no Try Again.

<img src="images/menu-panel.png" alt="The menu bar panel with a download in flight, three figures and a field for a model's address" width="340">

The field takes a model's address or its name. Paste `https://huggingface.co/org/name` (or `hf.co/org/name`, or
just `org/name`) and press Return: the main window opens on Discover with that model. A few words search instead.

Pasted text is read strictly. Only an address on `huggingface.co` or `hf.co` counts, and only the model's name is
taken from it. Anything else that looks like an address is refused and sent nowhere:

<img src="images/menu-panel-refused.png" alt="The panel refusing an address that only looks like Hugging Face's" width="340">

## Library

The models on this Mac: whether each runs on it, their format, their size, the apps each one is in, and whether its
files are verified against Hugging Face. The Mac is shown above the list, and each row is shaded by its answer, as
under [What fits this Mac](#what-fits-this-mac). The inspector shows one model in full. Activate puts it into an app
as clones; Deactivate takes it out again and leaves the stored copy; a model leaves Ollama whole or not at all,
because Ollama needs every file of it. While a model is being activated, the app's row says so. An app that
cannot use the model has no Activate button; its row says why, for example the version of Ollama that cannot run
the model's type. A model whose weights are stored can be activated even when small files of it are missing, such as
a README the app it came from did not download; activating it fetches them first.

![The Library screen](images/library.png)

## Discover

Search Hugging Face, or paste a model's name or address into the search field. The list says for each result whether
it runs on this Mac, and which are already installed. The inspector shows a model's variants with their sizes;
Download fetches one variant once and activates it in the apps you ticked.

The search list marks your favorites with a star.

### What fits this Mac

dedupd reads the Mac's chip, its memory and how much of the memory macOS lets the GPU use. It judges each model by
the size of its weights against that, by what the model is for, and by whether Bionic or Ollama can take it. Discover
and the Library show the Mac above the list, with the largest model that fits, and every row has an answer under
**Runs here**. The row is shaded by it:

| Runs here | Row | Meaning |
|---|---|---|
| **Bionic · Ollama** | green | These apps can take it, and the weights leave room for the context: by default they take at most four fifths of what the GPU may use |
| **Tight** | orange | It can be loaded, with little left for the context |
| **Too large** | red | The weights are more than the GPU may use, or than the lower limit you set. It can still be downloaded |
| **Unsupported** | red | A kind of model that Bionic and Ollama are not known to run: image, video or speech generation and recognition, and others. The Hugging Face cache can still hold it for the tools that do |
| **Needs GGUF/MLX** | none | Neither app takes this format, such as plain safetensors; look for a GGUF or MLX edition of the model |
| **Add-on only** | none | An adapter or a draft model, which helps another model |
| **Open to check** | none | A search result whose size is not known; its downloads are judged by their file sizes |

**Only what runs here** hides the other rows. In a model's details, each download is shaded the same way, and a
download that is tight, too large or of an unsupported kind is marked. The reason for an answer is in its tooltip.

Several quantizations of a GGUF model are one model in several sizes, and one is enough. Discover shows the
**Recommended** one (of those that fit, `Q4_K_M` first, then its neighbours), together with any that this Mac has or
is downloading; the rest are under **Other versions**. When none is recommended, the smallest is shown.

### Memory needed

A model's details say how much memory it needs, and so does each download: the weights and a quarter again for the
context, as the memory the GPU must be able to use. It is an estimate; a long context needs more.

These are estimates from sizes and formats. dedupd does not load a model to try it, and does not know which model
architectures an app's version supports.

Under Settings, **This Mac** holds a colour for each of the three shades, the strength of the shading, and the two
limits, in percent of what the GPU may use: how large weights may be and still fit (80 % as standard), and above
what size they are too large (100 % as standard). The colours belong to the app. The limits belong to the daemon, so
the command line judges by them too.

A search result has no file sizes yet, so its answer is an estimate from the model's number of parameters. A result
without that number, or whose number is far below the size in the model's name, is **Open to check**. A row also says
when the disk has not enough free space for what is left to download. The Daemon screen shows what was read of the
Mac, and `dedupd apps` prints it.

The kind is the task Hugging Face states for the model (for a GGUF without one, its architecture). A model whose
kind is not stated is judged by its format and size only. How much memory a model needs beyond its weights depends on
the context length it is run with. dedupd judges one Mac; running one model across two is not covered.

In a window too narrow for every column, Discover's table leaves out Likes and Params, and then Downloads; a
model's details show all three.

![The Discover screen](images/discover.png)

## Favorites

The star in a model's details, in Discover and in the Library, marks it as a favorite. This screen lists them, with
where each came from and the same details Discover shows. When dedupd has a Hugging Face token (the one `hf auth
login` stores, or `HF_TOKEN`), the models that account likes on Hugging Face are added to the favorites, read once
an hour and with Sync Now. Signing in or out takes effect without restarting the daemon; a new token's likes are
read at once. Likes are only read: Hugging Face does not let a program like a model. Taking the star off a liked
model keeps it off, and a model that is no longer liked on Hugging Face leaves the favorites unless it was starred
in dedupd. Without a token the liked models stay among the favorites as they were last read. The favorites are kept
in `~/.dedupd/favorites.json`. If that file cannot be read, dedupd moves it to `favorites.unreadable.json` before
it writes a new one.

## Downloads

The queue. A download can be paused, continued, retried, started ahead of the others and cancelled, and it
survives a restart of the daemon. While its files are being put into the apps, which is short, it cannot be paused
or cancelled. A cancelled download is not continued; it and a finished one can be removed
from the list. The figures at the top show the request budget Hugging Face allows; dedupd
adjusts its rate to the limits the source reports. A download that requires action, such as a gated model whose
terms have not been accepted, states what is required. Only jobs that fetch files are listed here; activating a
model that is already stored is listed under Activity. When an app does not take a downloaded model, the download
says which app and why.

![The Downloads screen](images/downloads.png)

## Activity

What happened to the models in the apps: each activation, deactivation, archive and restore, newest first, with
its result. An archive says how many files left the internal disk and how much space that freed, a restore how
much it copied back. A failure is listed with its reason, also an archive or restore the daemon refused to start,
and the sidebar counts failures until the screen has been opened. What is in progress is shown at the top: the
archive or restore with its progress, speed and time left, and the activations. Double-click an entry to open the
model in the Library. The command line adds its own activations, deactivations, archives and restores to the same
list, which is kept in `~/.dedupd/activity.jsonl`.

## Storage

Where the files are, and how much space sharing saves.

The Stores card lists each store: its name, its folder, the apps whose folders are on its disk (the apps it serves)
and what it holds. The store in dedupd's home is always there. **Add Store…** asks for a disk where an app keeps its
models, for example an external SSD that holds Ollama's folder, and a name, by default the disk's; dedupd keeps its
files in a folder named `dedupd` there. The disk must be APFS and attached, and hold no store yet. Each store's menu,
also on a right-click, renames it, shows it in the Finder or removes it; removing a store deletes nothing on its disk.
A change takes effect at once. A store and an archive cannot share a folder.

The Archives card lists each archive: its name, its folder, whether its disk is attached and what it holds. **Add
Archive…** asks for a disk or a folder (dedupd keeps its files in a folder named `dedupd` there) and a name, by
default the disk's. The first archive can be made the backup archive, which gets a copy of every download. Each
archive's menu, also on a right-click, renames it, makes it the backup archive, shows it in the Finder or removes it.
Removing an archive deletes nothing on its disk. A change takes effect at once. An archive on the same disk as the
store is marked as such: it does not protect against losing that disk. Clean up lists stored files that are no longer referenced
and removes them only after the list has been confirmed. Check the store reads every stored file and compares it with its sha256.
A file that is only in an archive is counted as such; while its disk is away it is counted as not looked for, not
as missing.

![The Storage screen](images/storage.png)

## Archiving a model

With an archive set, a model can be moved off the internal disk. **Archive…** asks which archive, when there is more
than one attached; the backup archive is offered first. The app says what will happen before it does anything, and
nothing is removed unless every copy in that archive has been verified. The model's inspector names the archives that
hold a copy of it. Restore brings the model back from any attached archive that holds it; with more than one store
attached, it asks which store, with the space free on each. While a model is being archived or restored, it cannot be
activated or deactivated.

## Stores on several disks

An app is given a model as clones of the files in the store on the disk of its folder, because a clone cannot cross
disks. A download goes to the store that serves the apps it is for, or to the store in dedupd's home when they are on
different disks. When a model is in one store and an app on another disk wants it, **Activate** says how much it will
copy into that disk's store and asks before it does; the other copy stays. An app whose folder is on a disk with no
store is not offered Activate; the Library says to add a store under Storage.

![The question the app asks before it archives a model](images/archive.png)

## Deleting a model

**Delete…** removes a model for good: out of every app, out of the Library, and its files out of every store and
every attached archive. It is in a model's details in the Library, and in the right-click menu of the model in the
Library, Discover and Favorites. The app first lists what will be
removed, including the copies in each archive. A file that another model also uses stays. Copies in an archive whose
disk is away stay until Clean up runs with the disk attached; the list names that archive. When a file in an app
cannot safely be removed, nothing is deleted. A model with a download or an activation that has not finished cannot
be deleted until it has finished or been cancelled. Deleting cannot be undone: to have the model again, download it again.

## Right-click menus

A right-click on a row offers what applies to it on that screen:

| Screen | Menu |
|---|---|
| Library | Activate, Deactivate, Archive or Restore, Check Hugging Face, favorite, Show in Discover, Delete |
| Discover and Favorites | Download Recommended, or Show in Library and Delete for a model dedupd has; favorite |
| Downloads | Pause, Continue, Retry, Cancel or Remove, as the job allows; Show in Library once done; Show in Discover |
| Activity | Show in Library for a model dedupd has; Show in Discover |

Each menu for a model also copies its name and opens its page on Hugging Face. A file in the Library's details can be
shown in the Finder.

## Daemon

The background service: install it, update it, stop it, start it, uninstall it. The settings on this screen are
the ones in `~/.dedupd/config.toml`.

![The Daemon screen](images/daemon.png)

The **Virus scanner** card shows whether ClamAV is on this Mac, which dedupd does not install: with none, it says how to
get one and offers Check Again. With one, Set Up asks first and says what it uses, that ClamAV's own settings are
not changed, and what is fetched and from where (signatures, about 115 MB, into dedupd's own folder). After that the
card shows the date of the signatures and Update Signatures. See [Safety](safety.md#the-virus-scanner).

When no daemon is running, the app reports it and offers to install the bundled daemon. Existing models are not
affected. When the daemon that answers is another build of dedupd than the app, the app says so and offers Update
on this screen.

![The app without a daemon, offering to install it](images/install.png)

## Updates

The app checks for a new release once a day, starting with the first release that carries the updater. A new
version is offered with what changed, and installed only when you say so. **Check for Updates…** in the app menu
checks at once. Under Settings, Updates shows the app's version and lets you turn the daily check off.

The feed the app reads and every update in it are signed; the app installs nothing whose signature does not match
the key it carries. A check sends GitHub the app's version and nothing about the Mac.

After an update, the app brings the installed daemon to the same version by itself, and the Daemon screen says
so. It waits while a model is being archived or restored; downloads continue after the daemon has started again.
A debug build of the app made from the source does not check for updates.

## The command in Terminal

Under Settings, General, **Command line** installs `dedupd` as a command in Terminal, as a link in `~/.local/bin` to the
copy inside the app, and removes it again. It is offered in the copy installed in `/Applications`. The command line
page says what it does and what it leaves alone.
