// After the build: a page at each address the site had when it showed the
// files of docs/, which sends the visitor to where that content is now. A
// static host has no redirects of its own.

import { access, mkdir, writeFile } from 'node:fs/promises'
import { join } from 'node:path'

const base = new URL(process.env.KRANTHO_SITE_BASE_URL || 'http://localhost:3000').pathname.replace(/\/$/, '')
const docs = 'https://github.com/descoped/dedupd/blob/main/docs'
const moved = {
  introduction: `${base}/`,
  apps: `${base}/compatibility/`,
  app: `${base}/guide/`,
  'command-line': `${base}/guide/#command-line`,
  'how-it-works': `${docs}/how-it-works.md`,
  development: `${docs}/development.md`,
  roadmap: `${base}/whats-new/#coming-next`,
}

for (const [from, to] of Object.entries(moved)) {
  const folder = join(import.meta.dirname, '..', 'out', from)
  // Never over a page the site has
  if (await access(folder).then(() => true, () => false)) throw new Error(`${from} is a page: remove its redirect`)
  await mkdir(folder)
  await writeFile(
    join(folder, 'index.html'),
    `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="robots" content="noindex"><title>Moved</title><meta http-equiv="refresh" content="0; url=${to}"><p>This page has moved to <a href="${to}">${to}</a>.</p></html>\n`,
  )
}
console.log(`redirects: ${Object.keys(moved).length} old addresses`)
