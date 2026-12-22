# Website

The product site, [dedupd.com](https://dedupd.com), built with [krantho](https://krantho.com)'s static mode and Next.js.
It is written for people who use the app. The technical reference is in [`docs/`](../docs) and is read on GitHub.
`.github/workflows/pages.yml` publishes the site when `site/` or `docs/images/` changes on `main`.

## Pages

| Page | Words | Layout |
|---|---|---|
| Home | `content/home.ts` | `components/landing.tsx` |
| Safety, Compatibility, Guide, What's new | `content/pages/<name>.md` | `app/[slug]/page.tsx` |

A page in `content/pages` starts with front matter: `title` (the menu and the browser tab), `description` (search
engines and `llms.txt`), `headline`, `lead` and `order` (the place in the menu). Its body is `##` sections; each
becomes a row with the heading on the left, so keep the headings short. A section whose first line is `*v1.2.3,
December 20, 2026*` is shown as a release on a timeline (`components/release.tsx`). Pictures are `images/<name>.png`
from `docs/images`. `content/pages/home.md` holds only the home page's title and description.

## Building

Needs Node 24 and pnpm (the version is in `package.json`).

```sh
cd site
pnpm install
pnpm dev        # http://localhost:3000
pnpm build      # the whole site as static files in out/
```

## Other files

| File | Purpose |
|---|---|
| `krantho.config.ts`, `krantho.collections.ts`, `lib/krantho.ts` | The site's settings, the collection of pages and the menu |
| `components/site-header.tsx`, `menu.tsx`, `section-address.tsx` | The header and menu of every page, and the page's address, which follows the section being read |
| `components/dial.tsx` | The app icon's dial, on the home page, behind headings and as disk gauges |
| `components/brand.tsx` | The logo, with the app icon's colours, and the GitHub link |
| `scripts/copy-images.mjs` | Copies `docs/images` into `public/images`; krantho makes AVIF and WebP copies |
| `scripts/download-link.mjs` | Finds the latest release's disk image for the download buttons |
| `scripts/redirects.mjs` | Sends the addresses of the former documentation pages to their new place |
| `scripts/app-icons.swift` | Makes `app/icon.png`, `apple-icon.png` and `favicon.ico` from the installed app |

## The logo

`docs/images/logo.svg` is the logo, `monogram.svg` and `wordmark.svg` its two parts. They are drawn with strokes only:
circles of one radius and straight stems with round ends. The monogram is one bowl with a stem down on the left and a
stem up on the right, a p and a d sharing the bowl, and the wordmark ends in it, so it reads dedupd. The files are
black, and white in dark mode; the header draws the same shapes, with the monogram in the app icon's colours.

The site's theme follows the app icon and is always dark. The heading font is [Jura](https://fontsource.org/fonts/jura)
(SIL Open Font License), served from the site.
