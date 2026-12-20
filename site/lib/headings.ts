import GithubSlugger from 'github-slugger'

const entities: Record<string, string> = { '&amp;': '&', '&lt;': '<', '&gt;': '>', '&quot;': '"', '&#39;': "'" }

/**
 * A page's HTML with the id GitHub gives each heading (github-slugger is the
 * algorithm GitHub uses), so a link such as `apps.md#limitations` leads to the
 * same place on the site as on GitHub, and the page can list its headings.
 */
export function withHeadingIds(html: string): string {
  const slugger = new GithubSlugger()
  return html.replace(/<h([1-6])>([\s\S]*?)<\/h\1>/g, (_, level: string, inner: string) => {
    const text = inner
      .replace(/<[^>]+>/g, '')
      .replace(/&(?:amp|lt|gt|quot|#39);/g, (e) => entities[e] ?? e)
    return `<h${level} id="${slugger.slug(text)}">${inner}</h${level}>`
  })
}
