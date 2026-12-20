import { site } from '../../lib/krantho'

// Written once at build, from the published pages
export const dynamic = 'force-static'

export async function GET(): Promise<Response> {
  // krantho lists docs/README.md at the address of the home page, which is the
  // landing page; the documentation's introduction is at /introduction/
  const xml = await site.sitemapXml()
  const first = /<url>\s*<loc>([^<]*)\/<\/loc>([\s\S]*?)<\/url>/.exec(xml)
  const withIntroduction = first
    ? xml.replace(
        first[0],
        `${first[0]}\n  <url>\n    <loc>${first[1]}/introduction/</loc>${first[2].replace('<priority>1.0</priority>', '<priority>0.8</priority>')}</url>`,
      )
    : xml
  return new Response(withIntroduction, {
    headers: { 'content-type': 'application/xml; charset=utf-8' },
  })
}
