import type { Metadata } from 'next'
import { Landing } from '../../components/landing'
import { home } from '../../content/home'
import { site } from '../../lib/krantho'

const { name, description } = site.config.site

export const metadata: Metadata = {
  title: { absolute: `${name}: ${home.hero.title}` },
  description,
  alternates: { canonical: '/' },
  openGraph: { title: `${name}: ${home.hero.title}`, description, url: '/' },
}

export default function Home(): Promise<React.ReactElement> {
  return Landing({ home })
}
