import Link from 'next/link'
import { downloadHref } from '../lib/download'
import { menuLinks, site } from '../lib/krantho'
import { GitHubLink, Logo } from './brand'
import { Menu } from './menu'

/** The one header of every page */
export async function SiteHeader(): Promise<React.ReactElement> {
  const [download, links] = await Promise.all([downloadHref(), menuLinks()])
  return (
    <header className="top">
      <div className="top-inner">
        <Link href="/" className="site-name" aria-label={`${site.config.site.name} home`}>
          <Logo />
        </Link>
        <Menu links={links} />
        <div className="top-actions">
          <GitHubLink />
          <a className="button button-small" href={download}>
            Download
          </a>
        </div>
      </div>
    </header>
  )
}
