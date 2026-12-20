import Link from 'next/link'
import { GitHubLink, Logo } from '../../components/brand'
import { MenuButton } from '../../components/menu-button'
import { docLinks, site } from '../../lib/krantho'

const { name } = site.config.site

// Every documentation page: the header with the logo, and the sidebar of pages
export default async function DocsLayout({
  children,
}: Readonly<{
  children: React.ReactNode
}>): Promise<React.ReactElement> {
  const links = await docLinks()
  const groups = [...new Set(links.map((link) => link.group))]
  return (
    <>
      <header className="site-header">
        <div className="site-header-inner">
          <Link href="/" className="site-name" aria-label={`${name} home`}>
            <Logo />
          </Link>
          <div className="header-actions">
            <GitHubLink />
            <MenuButton />
          </div>
        </div>
      </header>
      <div className="site-body">
        <nav id="site-nav" className="sidebar" aria-label="Documentation">
          {groups.map((group) => (
            <section key={group}>
              {group && <h2>{group}</h2>}
              <ul>
                {links
                  .filter((link) => link.group === group)
                  .map((link) => (
                    <li key={link.slug}>
                      <Link href={link.href}>{link.title}</Link>
                    </li>
                  ))}
              </ul>
            </section>
          ))}
        </nav>
        <main>{children}</main>
      </div>
    </>
  )
}
