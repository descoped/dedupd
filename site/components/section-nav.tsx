'use client'

import { useEffect, useState } from 'react'

/**
 * The links of the landing page's header: each points at a section, and the
 * link of the section in view is marked as the page scrolls.
 */
export function SectionNav({ items }: Readonly<{ items: { id: string; label: string }[] }>): React.ReactElement {
  const [active, setActive] = useState('')

  useEffect(() => {
    const sections = items
      .map((item) => document.getElementById(item.id))
      .filter((el): el is HTMLElement => el !== null)
    // The section that crosses the line a third of the way down the window
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) setActive(entry.target.id)
        }
      },
      { rootMargin: '-30% 0px -65% 0px' },
    )
    sections.forEach((section) => observer.observe(section))
    const top = () => {
      if (window.scrollY < 200) setActive('')
    }
    window.addEventListener('scroll', top, { passive: true })
    return () => {
      observer.disconnect()
      window.removeEventListener('scroll', top)
    }
  }, [items])

  return (
    <>
      {items.map((item) => (
        <a key={item.id} className="top-anchor" href={`#${item.id}`} aria-current={active === item.id ? 'location' : undefined}>
          {item.label}
        </a>
      ))}
    </>
  )
}
