---
name: dedupd-site
description: Change, extend or check the dedupd website (dedupd.com, `site/`): the landing page, the documentation pages from `docs/`, the screenshots and the download link. Use whenever the owner asks to edit the site's copy or layout, add a feature to the landing page, update the site after a release or a change of behaviour, or review how the site reads. Method and checks come from the krantho-docs-site skill.
---

# The dedupd site

The method is the `krantho-docs-site` skill. This file holds the owner's decisions for this site.

## Shape

- `/` is a landing page for a newcomer. Words: `site/content/home.ts` (typed by `home-types.ts`). Layout: `site/components/landing.tsx`, rules in `site/app/globals.css`, route group `site/app/(home)`. Screenshots are `docs/images/*.png` through `site/components/shot.tsx`.
- `/introduction/` and every other page are the Markdown of `docs/`, shown as GitHub shows it (`site/app/(docs)`). `docs/README.md` is the Introduction.
- The landing page is short on purpose: a hero and four sections (disk space, security, fit, keeping models), each a thing dedupd does for the reader, with a plain heading. The owner's rule: 3 to 5 dead-clear selling points that solve something for the reader; everything else is fluff and goes to the documentation. Security stays prominent.
- One header on every page (`site/components/site-header.tsx`). The landing page marks the section in view and the docs list the page's headings (`section-nav.tsx`, `on-this-page.tsx`); docs headings get GitHub's ids (`site/lib/headings.ts`).
- Readers: one. A person with a Mac who runs local models. Developers read `development.md`.

## Voice

- A narrator explaining why, then how, then what, in plain English. Prose first; a list only when the items are a sequence or a set of equals (the requirements, the numbered steps).
- Headings are sentences that say something. Sentences of at most 25 words, paragraphs of at most 3 sentences.
- No dashes as punctuation, no colon that reveals the point, no "not X but Y", no stock phrases, no speed claims that were not measured.
- Planned is called planned, untested is called untested. A clean scan never reads as "safe".
- No Touch ID in the copy: the override asks for the login password (and Touch ID or an Apple Watch where the Mac has one, which the site does not mention).
- Nothing about the owner's Mac anywhere in the repository; that goes into the dossier.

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
4. Read it as a newcomer: each heading and its first sentence make sense alone.
