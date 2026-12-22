import type { Metadata, Viewport } from 'next'
import { Analytics } from '../components/analytics'
import { SiteHeader } from '../components/site-header'
import { site } from '../lib/krantho'
import '@fontsource-variable/jura/wght.css'
import './globals.css'

const { name, description, baseUrl } = site.config.site

export const metadata: Metadata = {
  // Absolute URLs (canonical, Open Graph) start at the site's address, path included
  metadataBase: new URL(`${baseUrl.replace(/\/$/, '')}/`),
  title: { default: name, template: `%s — ${name}` },
  description,
}

// A phone lays the page out at its own width; its browser bars take the
// page's background
export const viewport: Viewport = {
  width: 'device-width',
  initialScale: 1,
  // The page's colour runs under a phone's notch; --gutter keeps the text clear of it
  viewportFit: 'cover',
  themeColor: '#030612',
}

export default function RootLayout({
  children,
}: Readonly<{
  children: React.ReactNode
}>): React.ReactElement {
  return (
    <html lang="en">
      <body>
        <a className="skip" href="#main">
          Skip to content
        </a>
        <SiteHeader />
        <main id="main" tabIndex={-1}>
          {children}
        </main>
        <footer className="site-footer">
          <div className="site-footer-inner">
            <span>
              © 2026 <a href="https://descoped.io/">Descoped</a> ·{' '}
              <a href="https://github.com/descoped/dedupd/blob/main/LICENSE">MIT License</a>
            </span>
            <span>
              <a href="https://github.com/descoped/dedupd/tree/main/docs">Technical reference</a> ·{' '}
              <a href="https://github.com/descoped/dedupd/issues">Report a problem</a> · Built with{' '}
              <a href="https://krantho.com">Krantho</a>
            </span>
          </div>
        </footer>
        <Analytics />
      </body>
    </html>
  )
}
