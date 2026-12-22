'use client'

import Link from 'next/link'
import { usePathname } from 'next/navigation'
import { useEffect, useState } from 'react'
import type { MenuLink } from '../lib/krantho'

/** The site's menu, the same on every page; behind a button on a narrow screen */
export function Menu({ links }: Readonly<{ links: MenuLink[] }>): React.ReactElement {
  const pathname = usePathname()
  const [open, setOpen] = useState(false)

  // A new page: the menu has done its work
  useEffect(() => {
    setOpen(false)
  }, [pathname])

  return (
    <>
      <nav id="menu" className={open ? 'top-nav top-nav-open' : 'top-nav'} aria-label="Site">
        {links.map((link) => (
          <Link key={link.slug} href={link.href} aria-current={pathname === link.href ? 'page' : undefined} onClick={() => setOpen(false)}>
            {link.title}
          </Link>
        ))}
      </nav>
      <button
        type="button"
        className="menu-button"
        aria-controls="menu"
        aria-expanded={open}
        aria-label={open ? 'Close the menu' : 'Open the menu'}
        onClick={() => setOpen((value) => !value)}
      >
        <svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
          {open ? <path d="M6 6l12 12M18 6L6 18" /> : <path d="M4 7h16M4 12h16M4 17h16" />}
        </svg>
      </button>
    </>
  )
}
