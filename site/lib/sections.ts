import { withHeadingIds } from './headings'

export interface Section {
  id: string
  title: string
  html: string
  /** A section about a release starts with `*v1.2.3, December 20, 2026*` */
  release?: { version: string; date: string }
}

/** A page's HTML cut at its `h2` headings: each section's heading and what follows it */
export function sectionsOf(html: string): Section[] {
  return withHeadingIds(html)
    .split(/(?=<h2 id=")/)
    .flatMap((part) => {
      const heading = /^<h2 id="([^"]+)">([\s\S]*?)<\/h2>/.exec(part)
      if (!heading) {
        if (part.trim()) throw new Error('A page starts with a section: put its opening words in `lead`')
        return []
      }
      const [whole, id, title] = heading
      const html = part.slice(whole.length)
      const release = /^\s*<p><em>v(\d+\.\d+\.\d+), ([^<]+)<\/em><\/p>/.exec(html)
      if (!release) return [{ id, title, html }]
      return [{ id, title, html: html.slice(release[0].length), release: { version: release[1], date: release[2] } }]
    })
}
