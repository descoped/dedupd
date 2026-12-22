import GithubSlugger from 'github-slugger'

const named: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'" }

/**
 * A page's HTML with the id GitHub gives each heading (github-slugger is the
 * algorithm GitHub uses), so a link such as `apps.md#limitations` leads to the
 * same place on the site as on GitHub, and the page can list its headings.
 * It matches headings krantho writes bare (`<h2>`), with no attributes.
 */
export function withHeadingIds(html: string): string {
  const slugger = new GithubSlugger()
  return html.replace(/<h([1-6])>([\s\S]*?)<\/h\1>/g, (_, level: string, inner: string) => {
    const text = inner
      .replace(/<[^>]*>?/g, '')
      .replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);/gi, (whole, code: string) => {
        if (code.startsWith('#x')) return String.fromCodePoint(Number.parseInt(code.slice(2), 16))
        if (code.startsWith('#')) return String.fromCodePoint(Number(code.slice(1)))
        return named[code] ?? whole
      })
    return `<h${level} id="${slugger.slug(text)}">${inner}</h${level}>`
  })
}
