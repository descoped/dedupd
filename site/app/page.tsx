import type { Metadata } from 'next'
import { SeoJsonLd } from '@krantho/ui-react/server'
import { Landing } from '../components/landing'
import { home } from '../content/home'
import { site } from '../lib/krantho'

const { name, description } = site.config.site
const title = `${name}: Shared model storage for Ollama, LM Studio and MLX`

export const metadata: Metadata = {
  title: { absolute: title },
  description,
  alternates: { canonical: '/' },
  openGraph: { title, description, url: '/' },
}

export default async function Home(): Promise<React.ReactElement> {
  return (
    <>
      <SeoJsonLd collection="pages" slug="index" />
      {await Landing({ home })}
    </>
  )
}
