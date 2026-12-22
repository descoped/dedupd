import type { MetadataRoute } from 'next'
import { site } from '../lib/krantho'

export const dynamic = 'force-static'

/** The name, icon and colours when the site is added to a phone's home screen */
export default function manifest(): MetadataRoute.Manifest {
  const { name, description } = site.config.site
  return {
    name,
    short_name: name,
    description,
    start_url: '/',
    display: 'browser',
    background_color: '#030612',
    theme_color: '#030612',
    icons: [
      { src: '/icons/192.png', sizes: '192x192', type: 'image/png' },
      { src: '/icons/512.png', sizes: '512x512', type: 'image/png' },
      { src: '/icons/maskable.png', sizes: '512x512', type: 'image/png', purpose: 'maskable' },
    ],
  }
}
