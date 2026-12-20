import { site } from '../../lib/krantho'

// Written once at build, from the published pages
export const dynamic = 'force-static'

export async function GET(): Promise<Response> {
  // The pages are listed from the collection; the documentation's introduction
  // (docs/README.md) is at /introduction/ and the home page is the landing page
  const base = site.config.site.baseUrl.replace(/\/$/, '')
  const text = (await site.llmsTxt()).replace(
    '## docs\n\n',
    `## docs\n\n- [Introduction](${base}/introduction/): What dedupd is, its features, status, requirements and how to install it.\n`,
  )
  return new Response(text, {
    headers: { 'content-type': 'text/plain; charset=utf-8' },
  })
}
