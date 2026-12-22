---
name: dedupd-site
description: Change, extend or check the dedupd website (dedupd.com, `site/`): the landing page, the documentation pages from `docs/`, the screenshots and the download link. Use whenever the owner asks to edit the site's copy or layout, add a feature to the landing page, update the site after a release or a change of behaviour, or review how the site reads. Method and checks come from the krantho-docs-site skill.
---

# The dedupd site

The method is the `krantho-docs-site` skill. This file holds the owner's decisions for this site.

## Shape

- `/` is a landing page for a newcomer. Words: `site/content/home.ts` (typed by `home-types.ts`). Layout: `site/components/landing.tsx`, rules in `site/app/globals.css`, route group `site/app/(home)`. Screenshots are `docs/images/*.png` through `site/components/shot.tsx`.
- `/introduction/` and every other page are the Markdown of `docs/`, shown as GitHub shows it (`site/app/(docs)`). `docs/README.md` is the Introduction.
- The landing page is short on purpose: a hero and four sections (storage, safety checks, memory fit, retention). The owner's rule: 3 to 5 sections, each a clear benefit stated as what dedupd does and how; everything else goes to the documentation. Safety stays prominent. There is no closing call to action, because it repeated the hero.
- One header on every page (`site/components/site-header.tsx`). The landing page marks the section in view and the docs list the page's headings (`section-nav.tsx`, `on-this-page.tsx`); docs headings get GitHub's ids (`site/lib/headings.ts`).
- Reader: a technical Mac user who runs local models and knows GGUF, quantization, checksums and disk volumes. Developers of dedupd read `development.md`.

## Voice

Direct engineering English: what dedupd does, the mechanism, then the limits. The owner rejected the earlier narrator's voice as artificial (2026-12-22). These rules cover `site/`, `docs/` and the root `README.md`.

- **Standard terms, no circumlocutions.** Name the mechanism (`APFS clone`, `content-addressed store`, `checksum`, `header`, `Unix socket`). A plain paraphrase of a known term reads as artificial.
- **Headings are short noun phrases** in sentence case (`Memory fit for each model`), not sentences, slogans or commands to the reader.
- **One word per concept:** `check` (the safety check), `inspection` (one stage of it), `finding` (`forbidden` or `caution`), `activate`, `store`, `archive`. Explain dedupd's own terms once and link to the terminology table in `how-it-works.md`.
- **Address the reader as "you"** or name "the user", never "the owner".
- One idea per sentence, about 25 words at most; at most three sentences per paragraph. A table for sets of unlike facts, a numbered list for steps.
- No marketing words, no rhetorical devices (a colon that reveals the point, "not X but Y", asides between dashes, personified software), no speed claims that were not measured.
- Leave out how a screen is decorated and how the text was tested. Say what the user can do and what happens.
- Planned is called planned, untested is called untested. A check without findings never reads as "safe".
- The override asks for the login password. Do not mention Touch ID.
- Nothing about the owner's Mac anywhere in the repository; that goes into the dossier.

| Avoid | Write |
|---|---|
| Stop storing the same model three times | Deduplicated storage with APFS clones |
| Keep your models, and stay in control | Local retention and archives |
| a model that fails the look | a model that fails the check |
| what stands outside the tags | text outside template expressions |
| a file once found stays held against | detections persist until a newer signature set clears the file |
| the look at a model before its weights are fetched | pre-download inspection |

Two claims were wrong in earlier copy, so check them whenever they are touched. ClamAV scans after the download, never before it. Activation does not overwrite model files an app already has (it can update an Ollama manifest of the same model and the cache's branch file), and reclaim replaces a duplicate with a clone of identical content.

## Facts

Every statement and every command on the site is checked against the code or by running the released program before it is written. The landing copy was fact-checked claim by claim on 2026-12-20 (50 claims, 13 corrected). When behaviour changes, change the code and tests first, then the copy.

## After a release

1. Move the version in `README.md` and `docs/README.md`, and `softwareVersion` where the site config names it.
2. The download button follows the latest release by itself: `site/scripts/download-link.mjs` runs before the build, and Pages builds again when a release is published.
3. Check the live page names the new disk image.

## Checks before merging

1. `cd site && pnpm build` passes.
2. `python3 -I ~/.claude/skills/krantho-docs-site/scripts/check-md.py docs`.
3. Look at the landing page in light and dark at 1440, 820 and 390 pixels wide: no horizontal overflow, nothing clipped, screenshots readable. `site/AGENTS.md` and `site/next-env.d.ts` are written by the dev server and are never committed.
4. Read it as the reader above: each heading says what the section holds, and dedupd's own terms are explained.
