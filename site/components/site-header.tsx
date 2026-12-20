import Link from 'next/link'
import { downloadHref } from '../lib/download'
import { site } from '../lib/krantho'
import { GitHubLink, Logo } from './brand'
import { MenuButton } from './menu-button'
import { SectionNav } from './section-nav'

const { name } = site.config.site

const sections = [
  { id: 'save', label: 'Disk space' },
  { id: 'security', label: 'Security' },
  { id: 'fit', label: 'Your Mac' },
  { id: 'keep', label: 'Your models' },
]

/** The one header of every page; the home page adds the links to its sections */
export async function SiteHeader({ home = false }: Readonly<{ home?: boolean }>): Promise<React.ReactElement> {
  const download = await downloadHref()
  return (
    <header className="top">
      <div className="top-inner">
        <Link href="/" className="site-name" aria-label={`${name} home`}>
          <Logo />
        </Link>
        <nav className="top-nav" aria-label="Site">
          {home && <SectionNav items={sections} />}
          <Link href="/introduction/">Documentation</Link>
        </nav>
        <div className="top-actions">
          <GitHubLink />
          <a className="button button-small" href={download}>
            Download
          </a>
          {!home && <MenuButton />}
        </div>
      </div>
    </header>
  )
}
