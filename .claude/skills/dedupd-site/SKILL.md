---
name: dedupd-site
description: Change, extend or check the dedupd website (dedupd.com, `site/`) and the wording of the technical reference (`docs/`). Use whenever the owner asks to edit the site's copy or layout, add a page or feature, update the site after a release or a change of behaviour, or review how the site or the docs read.
---

# The dedupd site

This file holds the owner's decisions for this site. The `krantho-docs-site` skill has general craft, but its rule that a site mirrors `docs/` does not apply here.

## Shape (agreed with the owner, 2026-12-22)

- dedupd.com is a pure product site for the app's users: Home, Safety, Compatibility, Guide, What's new. It is not a documentation site. Development, architecture, the full command reference and the full roadmap are in `docs/`, read on GitHub, and linked.
- One site: every page has the same header, menu, width, type and opening. No sidebar and no separate layout for any page. A section's heading stays in view beside its text, and the address follows the scroll.
- **Never introduce a submenu.** The header's menu is the only navigation on the site. That rules out a bar of section links, tabs, a dropdown under a menu item, a sidebar, an "On this page" list and a table of contents, on every page and at every width. The owner called the one that was built "horrible user experience" and does not like submenus at all. When a page feels too long to scroll, shorten it or split it; do not add navigation. This holds over any other skill or example that suggests one. (The button that opens the header's menu on a phone is that same menu.)
- Home is a hero and four sections (storage, safety, memory fit, keeping models), each a benefit that solves something for the reader. The owner's rule: 3 to 5 dead-clear selling points. There is no closing call to action, because it repeated the hero.
- Words are in `site/content`, layout in code (`site/README.md`). Outline first for a new page or a new shape, and build after the owner agrees.

## Voice of the site

The reader is a tech-savvy person who runs local models in Ollama, LM Studio or MLX and knows GGUF, quantization and GPU memory. They want to know what dedupd does for them, not how it is built.

### Never write word salad

The owner hates it: a line that sounds pleasant, carries no technical content and leaves the reader to work out what is meant. Every heading, lead and sentence states a fact in technical words the reader already uses: an app, a format, a file, a size, a command, a button, an action and its result.

| Rejected or removed | Written instead | Why |
|---|---|---|
| Works with the apps you already run | Supported apps and model formats | Does not say which apps or what works |
| Up and running in a few minutes | Install and use dedupd | A mood, and a time nobody measured |
| You learn what runs on this Mac before anything is placed | Check GPU memory before you download | "Learn", "anything" and "placed" hide the subject |
| 0.7: Safety checks | Safety checks for downloads, with a v0.7.0 tag and the date | A bare number means nothing in a heading |
| You get your disk space back, and your apps work as before | dedupd shares the files with your AI apps through APFS clones | A promise in place of what the program does |
| Good habits | How to choose safer models | Habits of what? |
| First model, Other tools, Your Mac, Limits | Download a model, Local Hugging Face endpoint, Mac requirements, What doesn't work | A label that needs the text below it |

Test every line before it goes in, and rewrite or delete it when one answer is no:

1. Read alone, without the page around it, does it say exactly what is meant?
2. Does it name the thing (Ollama, GGUF, 16 GB, `dedupd status`) instead of "apps you love", "anything", "everything", "it just works", "seamless", "effortless", "powerful", "simple"?
3. Would it be false or odd on another product's site? If it fits any product, it says nothing.
4. Can it be checked against the code or a measurement?

### Style: direct technical language

- Subject, verb, object: what dedupd does, to which file, in which app, with what result. "dedupd replaces duplicate files with APFS clones", not "you get your disk space back". Prefer the exact verb: scan, inspect, verify, block, clone, activate, archive, restore.
- Give the number, format or command when there is one (80% of the GPU memory limit, SHA-256, `df`).
- State the benefit as a technical fact: "One 16 GB model, three apps, 16 GB on disk".
- A page's heading names what the page holds. A section's heading is a few words and names what is under it.
- No bold in body text: no bold label at the start of a list item, no bold screen or button names, no bold in tables. Headings are the only bold text. The owner found the pages over-formatted. A list whose items need a label is a table. Button and screen names are written with their capitals, and with quotation marks when they would be misread ("Install and Start").
- Speak to "you". Contractions are fine. Short sentences, short paragraphs.
- Use the words of the reader's tools (GGUF, chat template, APFS). Leave out dedupd's internals: placer, content-addressed, adoption, reclaim, finding, revision. Technical does not mean a spec sheet for developers, which was rejected too.
- On the Guide, name the exact buttons and screens.
- No hype, no slogans, no metaphors, no colon that reveals the point, no asides between dashes, no speed claims that were not measured.
- Planned is called planned, untested is called untested. No findings never reads as "safe". No Touch ID.

## Voice of `docs/` and the README

Direct engineering English: standard terms, noun-phrase headings, one word per concept (`check`, `inspection`, `finding`, `activate`, `store`, `archive`), "you" or "the user" and never "the owner". Tables for sets of facts.

## Facts

Every statement and command, on the site and in `docs/`, is checked against the code or by running the released program. When behaviour changes, change the code and tests first, then `docs/`, then the site. These were wrong before, so check them whenever they are touched:

- ClamAV scans after the download, never before it.
- Activation does not overwrite model files an app already has (it can update an Ollama manifest of the same model and the cache's branch file). Reclaim replaces a duplicate with a clone of identical content.
- Models already in an app are checked when activated, not when adopted.
- Nothing about the owner's Mac goes into the repository.

## After a release

1. `README.md`: the version. `site/content/pages/whats-new.md`: a section at the top for the release. The first line under the heading is `*v1.2.3, December 20, 2026*`, which puts it on the timeline with a version tag, the date and a link to its release notes. The heading says what the release brings, never only a number. Then one or two sentences and a few short points.
2. Compatibility and Guide, when a tested app version or a screen changed.
3. The download buttons follow the latest release by themselves; Pages builds again when a release is published.

## Checks before merging

1. `cd site && pnpm build` passes, and every internal link and anchor in `out/` resolves. Renaming a `##` heading changes its anchor.
2. `python3 -I ~/.claude/skills/krantho-docs-site/scripts/check-md.py docs`.
3. Look at every page in light and dark at 1440, 820, 390 and 360 pixels wide: no horizontal overflow, nothing clipped, the menu opens on a phone, the address follows the section read.
4. List every heading and lead (`grep -hE '^(headline|lead|## )' content/pages/*.md`, and `content/home.ts`) and put each through the four questions under "Never write word salad".
5. No bold: `grep -n '\*\*' content/pages/*.md` finds nothing.
6. No submenu: each page in `out/` has one `<nav>`, the header's (`grep -o '<nav' out/guide/index.html | wc -l` gives 1).
7. `site/AGENTS.md` and `site/next-env.d.ts` are written by the build and are never committed.
