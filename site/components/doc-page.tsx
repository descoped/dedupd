import type { Metadata } from 'next'
import Link from 'next/link'
import { notFound } from 'next/navigation'
import { getCMSContent, resolveSeoContent, SeoJsonLd } from '@krantho/ui-react/server'
import { withDownloadLink } from '../lib/download'
import { withHeadingIds } from '../lib/headings'
import { docHref, docLinks, site } from '../lib/krantho'

/** A docs page's title, description and canonical address */
export async function docMetadata(slug: string): Promise<Metadata> {
  const seo = await resolveSeoContent('docs', slug)
  return {
    title: slug === 'index' ? { absolute: seo.title } : seo.title,
    description: seo.description,
    alternates: { canonical: docHref(slug) },
    openGraph: { title: seo.title, description: seo.description, url: docHref(slug) },
  }
}

/** A docs page: its title, description, markdown body and the pages before and after it */
export async function DocPage({ slug }: Readonly<{ slug: string }>): Promise<React.ReactElement> {
  const doc = await site.loader.getPublished({ collection: 'docs', slug })
  if (!doc) notFound()
  const links = await docLinks()
  const at = links.findIndex((link) => link.slug === slug)
  const previous = at > 0 ? links[at - 1] : undefined
  const next = at >= 0 ? links[at + 1] : undefined
  // The files in docs/ are also read on GitHub, so each starts with its own
  // `# Title`; the page then shows that and not the title from the frontmatter
  const ownHeading = /^\s*# /.test(doc.body)
  // The markdown as krantho renders it (as CMSMarkdownServer would; each
  // picture with its smaller copies), with the download button's link set
  // here, before Next records the page
  const html = withHeadingIds(await withDownloadLink((await getCMSContent('docs', slug)).html))
  return (
    <article className="doc">
      {/* The home page (the landing page) carries the data of the index entry, whose address is / */}
      {slug !== 'index' && <SeoJsonLd collection="docs" slug={slug} />}
      {!ownHeading && <h1>{String(doc.fields.title)}</h1>}
      {!ownHeading && <p className="lead">{String(doc.fields.description)}</p>}
      <div className="cms-markdown prose" dangerouslySetInnerHTML={{ __html: html }} />
      <nav className="pager" aria-label="Pages">
        {previous && (
          <Link href={previous.href} rel="prev">
            ← {previous.title}
          </Link>
        )}
        {next && (
          <Link href={next.href} rel="next">
            {next.title} →
          </Link>
        )}
      </nav>
    </article>
  )
}
