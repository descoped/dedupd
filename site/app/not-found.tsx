import Link from 'next/link'

// 404.html: GitHub Pages serves it for an address the site has no page for
export default function NotFound(): React.ReactElement {
  return (
    <header className="page-hero">
      <h1>Page not found</h1>
      <p className="hero-lead">
        There is no page at this address. <Link href="/">Go to the home page</Link>
      </p>
    </header>
  )
}
