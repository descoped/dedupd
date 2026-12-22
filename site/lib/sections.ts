import { withHeadingIds } from './headings'

export interface Section {
  id: string
  title: string
  html: string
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
      return [{ id: heading[1], title: heading[2], html: part.slice(heading[0].length) }]
    })
}
