'use client'

import { usePathname } from 'next/navigation'
import { useEffect, useState } from 'react'

interface Heading {
  id: string
  text: string
}

/**
 * The headings of the page being read, as a list at its right edge. The
 * heading in view is marked as the page scrolls. It reads the page's own
 * `h2` headings, so no document needs anything added.
 */
export function OnThisPage(): React.ReactElement | null {
  const pathname = usePathname()
  const [headings, setHeadings] = useState<Heading[]>([])
  const [active, setActive] = useState('')

  useEffect(() => {
    const found = [...document.querySelectorAll<HTMLElement>('.doc h2[id]')].map((el) => ({
      id: el.id,
      text: el.textContent ?? '',
    }))
    setHeadings(found)
    setActive(found[0]?.id ?? '')
    if (found.length === 0) return
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) setActive(entry.target.id)
        }
      },
      { rootMargin: '-10% 0px -75% 0px' },
    )
    found.forEach((h) => {
      const el = document.getElementById(h.id)
      if (el) observer.observe(el)
    })
    // At the foot of the page the last heading can no longer reach the line, so it is marked there
    const atFoot = () => {
      if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4) {
        setActive(found[found.length - 1]?.id ?? '')
      }
    }
    window.addEventListener('scroll', atFoot, { passive: true })
    return () => {
      observer.disconnect()
      window.removeEventListener('scroll', atFoot)
    }
  }, [pathname])

  if (headings.length < 2) return null
  return (
    <nav className="on-this-page" aria-label="On this page">
      <h2>On this page</h2>
      <ul>
        {headings.map((h) => (
          <li key={h.id}>
            <a href={`#${h.id}`} aria-current={active === h.id ? 'location' : undefined}>
              {h.text}
            </a>
          </li>
        ))}
      </ul>
    </nav>
  )
}
