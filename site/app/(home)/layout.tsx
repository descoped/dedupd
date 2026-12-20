import Link from 'next/link'
import { GitHubLink, Logo } from '../../components/brand'
import { downloadHref } from '../../lib/download'
import { site } from '../../lib/krantho'

const { name } = site.config.site

// The landing page: a header with the way into each part of the page, the
// documentation and the download
export default async function HomeLayout({
  children,
}: Readonly<{
  children: React.ReactNode
}>): Promise<React.ReactElement> {
  const download = await downloadHref()
  return (
    <>
      <a className="skip" href="#main">
        Skip to content
      </a>
      <header className="top">
        <div className="top-inner">
          <Link href="/" className="site-name" aria-label={`${name} home`}>
            <Logo />
          </Link>
          <nav className="top-nav" aria-label="This page">
            <a className="top-anchor" href="#how">How it works</a>
            <a className="top-anchor" href="#tour">What you get</a>
            <a className="top-anchor" href="#apps">Apps</a>
            <Link href="/introduction/">Documentation</Link>
          </nav>
          <div className="top-actions">
            <GitHubLink />
            <a className="button button-small" href={download}>
              Download
            </a>
          </div>
        </div>
      </header>
      <main className="home" id="main" tabIndex={-1}>{children}</main>
    </>
  )
}
