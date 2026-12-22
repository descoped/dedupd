import type { Metadata } from 'next'
import { notFound } from 'next/navigation'
import { getCMSContent, resolveSeoContent, SeoJsonLd } from '@krantho/ui-react/server'
import { DialBackdrop } from '../../components/dial'
import { Release } from '../../components/release'
import { SectionAddress } from '../../components/section-address'
import { sectionsOf } from '../../lib/sections'
import { site } from '../../lib/krantho'

// One page for each file in content/pages but the home page's
export const dynamicParams = false

export async function generateStaticParams(): Promise<{ slug: string }[]> {
  return (await site.params('pages')).filter((page) => page.slug !== 'index')
}

interface Props {
  params: Promise<{ slug: string }>
}

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { slug } = await params
  const { title, description } = await resolveSeoContent('pages', slug)
  return {
    title,
    description,
    alternates: { canonical: `/${slug}/` },
    openGraph: { title, description, url: `/${slug}/` },
  }
}

export default async function Page({ params }: Props): Promise<React.ReactElement> {
  const { slug } = await params
  const page = await site.loader.getPublished({ collection: 'pages', slug })
  if (!page) notFound()
  const sections = sectionsOf((await getCMSContent('pages', slug)).html)
  return (
    <>
      <SeoJsonLd collection="pages" slug={slug} />
      <header className="page-hero">
        <DialBackdrop />
        <h1>{String(page.fields.headline)}</h1>
        <p className="hero-lead">{String(page.fields.lead)}</p>
      </header>
      <SectionAddress ids={sections.map((section) => section.id)} />
      {sections.map((section) =>
        section.release ? (
          <Release key={section.id} section={section} release={section.release} />
        ) : (
          <section className="row" id={section.id} key={section.id}>
            <h2 dangerouslySetInnerHTML={{ __html: section.title }} />
            <div className="prose" dangerouslySetInnerHTML={{ __html: section.html }} />
          </section>
        ),
      )}
    </>
  )
}
