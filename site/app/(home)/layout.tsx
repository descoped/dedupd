import { SiteHeader } from '../../components/site-header'

// The landing page: the shared header with the links to its sections
export default function HomeLayout({
  children,
}: Readonly<{
  children: React.ReactNode
}>): React.ReactElement {
  return (
    <>
      <a className="skip" href="#main">
        Skip to content
      </a>
      <SiteHeader home />
      <main className="home" id="main" tabIndex={-1}>
        {children}
      </main>
    </>
  )
}
