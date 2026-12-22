import { readFile } from 'node:fs/promises'
import { join } from 'node:path'

const latestRelease = 'https://github.com/descoped/dedupd/releases/latest'

const image =
  /^https:\/\/github\.com\/descoped\/dedupd\/releases\/download\/v\d[0-9A-Za-z.+-]*\/dedupd-\d[0-9A-Za-z.+-]*\.dmg$/

/**
 * Where the download buttons lead: the latest release's disk image as
 * scripts/download-link.mjs found it before the build, else the release page.
 */
export async function downloadHref(): Promise<string> {
  try {
    const text = await readFile(join(process.cwd(), 'generated', 'download.json'), 'utf8')
    const found = (JSON.parse(text) as { image?: unknown }).image
    if (typeof found === 'string' && image.test(found)) return found
  } catch {
    // GitHub could not be asked at build time: the release page will do
  }
  return latestRelease
}
