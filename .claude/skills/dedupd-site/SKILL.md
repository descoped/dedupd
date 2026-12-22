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
- Home is a hero and five sections (storage, model sources and editions, safety, memory fit, keeping models), each a benefit that solves something for the reader. The owner's rule: 3 to 5 dead-clear selling points. There is no closing call to action, because it repeated the hero.
- Words are in `site/content`, layout in code (`site/README.md`). Outline first for a new page or a new shape, and build after the owner agrees.

## Theme: the app icon

The owner wants the whole site to follow the macOS app icon (`macos-app/Dedupd/AppIcon.icon`), which he finds by far the best-looking part of the product. The icon is the only source of the look. Do not borrow from a game, a film or another brand: no copied colour schemes, lettering, glitch effects or names.

- What the icon is: a deep navy instrument with one light inside it; a glass monogram from ice to electric blue; a dial of 60 ticks, a thin ring and four arcs; a rim of light on its edge.
- Tokens at the top of `site/app/globals.css`: `--bg` to `--bg-foot` (the icon's ground), `--ice` to `--electric` (the glass), `--hud` (the dial's lines), `--rim` (the edge of a panel). `--warm` is the only other hue and means disk space wasted. A new colour needs a meaning.
- Always dark, as the icon is; there is no light version.
- `components/dial.tsx` has the icon's geometry. On the dial of the home page the monogram is the store and each arc is an app; on the disk dials a tick is 1 GB. A dial shows a fact; it is not a pattern to fill space with. The one exception is the faint dial behind a page's heading.
- Headings and numbers on dials are in Jura (SIL Open Font License, served from the site), whose round, even strokes match the monogram. Text is in the system font, labels on instruments in the monospaced one.
- Glow marks what is lit: the monogram, the main button, a used tick. Text has no glow. Movement stops with "reduce motion".

## Screens

The site must work on every device: iPhone, iPad, Android phones, foldables and tablets, each in portrait and in landscape, and desktops from 1280 points to 4K, 5K, 6K and ultrawide (the owner, 2026-12-22).

- Every size is in rem, icons too. From about 1900 points wide the root text size grows with the window (width and height), so the page fills a large display.
- Text keeps `--gutter` from the sides, which clears a notch. Links in the header and footer are 44 points high for a finger.
- A phone in landscape has its own rules at the end of `globals.css`: the first screen fits without scrolling.
- A glow on a part of an SVG is an SVG filter; Safari ignores CSS `drop-shadow` there.
- Pictures of the app are 2880 pixels wide (taken on a Retina display). krantho makes the smaller AVIF and WebP copies; `sizes` must say how wide the picture is shown, also from 1900 points up.
- Before a change of layout is merged, load every page in WebKit, Chromium and Firefox at these sizes and check: no sideways scrolling, nothing past the edge, no table that scrolls, no header parts that overlap.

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
- Say what the software does, to what, with the number: "blocks" and "warns", not "a serious finding"; "hashes new files and replaces duplicates with APFS clones", not "frees space". A set of properties is a table. A sentence that only introduces the next one is deleted. (The owner had all pages rewritten for this on 2026-12-22.)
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
2. A new feature goes on the pages a reader uses, not only in What's new: Home when it is a selling point, Compatibility for what works with it and what does not, Guide for how to use it, Safety when a check differs. (ModelScope was missed this way in 0.9.0.)
3. The pictures in `docs/images/`, when a screen changed: take them from the `screenshots-1` artifact of the release's `uitest.yml` run.
4. The download buttons follow the latest release by themselves; Pages builds again when a release is published.

## Checks before merging

1. `cd site && pnpm build` passes, and every internal link and anchor in `out/` resolves. Renaming a `##` heading changes its anchor.
2. `python3 -I ~/.claude/skills/krantho-docs-site/scripts/check-md.py docs`.
3. Look at every page at 1440, 820, 390 and 360 pixels wide: no horizontal overflow, nothing clipped, the menu opens on a phone, the address follows the section read.
4. List every heading and lead (`grep -hE '^(headline|lead|## )' content/pages/*.md`, and `content/home.ts`) and put each through the four questions under "Never write word salad".
5. No bold: `grep -n '\*\*' content/pages/*.md` finds nothing.
6. No submenu: each page in `out/` has one `<nav>`, the header's (`grep -o '<nav' out/guide/index.html | wc -l` gives 1).
7. `site/AGENTS.md` and `site/next-env.d.ts` are written by the build and are never committed.
