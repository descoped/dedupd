import { createStaticSite } from '@krantho/static'
import { initServerLoader } from '@krantho/ui-react/server'
import config from '../krantho.config'
import { collections } from '../krantho.collections'

// `sizes` is the width of a picture in a page's section: the right-hand column
// from a 64rem window up, else the window less its padding.
export const site = createStaticSite({
  config,
  collections,
  images: { sizes: '(min-width: 1900px) 40vw, (min-width: 64rem) 46rem, calc(100vw - 3rem)' },
})
initServerLoader(site.loader, site.rendering)

export interface MenuLink {
  slug: string
  title: string
  href: string
}

/** The pages of the menu, in order: every page but the home page */
export async function menuLinks(): Promise<MenuLink[]> {
  const pages = await site.loader.listPublishedSummaries('pages')
  return pages
    .filter((page) => page.slug !== 'index')
    .sort((a, b) => Number(a.fields.order) - Number(b.fields.order))
    .map((page) => ({ slug: page.slug, title: String(page.fields.title), href: `/${page.slug}/` }))
}
