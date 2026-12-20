import type { Metadata, Viewport } from 'next'
import { Analytics } from '../components/analytics'
import { site } from '../lib/krantho'
import './globals.css'

const { name, description, baseUrl } = site.config.site

export const metadata: Metadata = {
  // Absolute URLs (canonical, Open Graph) start at the site's address, path included
  metadataBase: new URL(`${baseUrl.replace(/\/$/, '')}/`),
  title: { default: name, template: `%s — ${name}` },
  description,
}

// A phone lays the page out at its own width; its browser bars take the
// page's background, light or dark
export const viewport: Viewport = {
  width: 'device-width',
  initialScale: 1,
  themeColor: [
    { media: '(prefers-color-scheme: light)', color: '#ffffff' },
    { media: '(prefers-color-scheme: dark)', color: '#111418' },
  ],
}

export default function RootLayout({
  children,
}: Readonly<{
  children: React.ReactNode
}>): React.ReactElement {
  return (
    <html lang="en">
      <body>
        {children}
        <footer className="site-footer">
          <div className="site-footer-inner">
            <span>
              A <a href="https://descoped.io/">Descoped</a> product · © 2026 ·{' '}
              <a href="https://github.com/descoped/dedupd/blob/main/LICENSE">MIT License</a>
            </span>
            <span>
              Built with <a href="https://krantho.com">Krantho</a>
            </span>
          </div>
        </footer>
        <Analytics />
      </body>
    </html>
  )
}
