import { site } from '../../lib/krantho'

// Written once at build, from the published pages
export const dynamic = 'force-static'

const docs = 'https://github.com/descoped/dedupd/blob/main/docs'

export async function GET(): Promise<Response> {
  // The technical reference is on GitHub; an assistant needs its addresses
  const text = `${(await site.llmsTxt()).trimEnd()}

## Technical reference

- [Command line](${docs}/command-line.md): every command, option and setting.
- [Apps and formats](${docs}/apps.md): placement methods, disk space and limitations.
- [Safety](${docs}/safety.md): every check, the override and ClamAV scanning.
- [How it works](${docs}/how-it-works.md): the store, clones, placement and archives.
`
  return new Response(text, {
    headers: { 'content-type': 'text/plain; charset=utf-8' },
  })
}
