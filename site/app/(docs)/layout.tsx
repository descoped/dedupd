import Link from 'next/link'
import { OnThisPage } from '../../components/on-this-page'
import { SiteHeader } from '../../components/site-header'
import { docLinks } from '../../lib/krantho'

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
      <SiteHeader />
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
        <OnThisPage />
      </div>
    </>
  )
}
