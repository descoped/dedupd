'use client'

import { useEffect, useRef, useState } from 'react'

/**
 * The sections of the page being read, in a bar that stays under the header.
 * The section in view is marked as the page scrolls. `title` is the heading's
 * own HTML, from the site's own files.
 */
export function SectionNav({ items }: Readonly<{ items: { id: string; title: string }[] }>): React.ReactElement {
  const [active, setActive] = useState(items[0]?.id ?? '')
  const list = useRef<HTMLUListElement>(null)

  useEffect(() => {
    const ids = items.map((item) => item.id)
    const mark = () => {
      const atFoot = window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4
      // The last section whose top has passed a line a quarter down the window
      const passed = ids.filter((id) => (document.getElementById(id)?.getBoundingClientRect().top ?? Infinity) < window.innerHeight / 4)
      setActive((atFoot ? ids.at(-1) : passed.at(-1)) ?? ids[0] ?? '')
    }
    mark()
    window.addEventListener('scroll', mark, { passive: true })
    window.addEventListener('resize', mark)
    return () => {
      window.removeEventListener('scroll', mark)
      window.removeEventListener('resize', mark)
    }
  }, [items])

  // On a narrow screen the bar scrolls sideways: keep the marked link in it
  useEffect(() => {
    const bar = list.current
    const link = bar?.querySelector<HTMLElement>('[aria-current]')
    if (bar && link) bar.scrollTo({ left: link.offsetLeft - bar.clientWidth / 2 + link.offsetWidth / 2 })
  }, [active])

  return (
    <nav className="sections" aria-label="On this page">
      <ul ref={list}>
        {items.map((item) => (
          <li key={item.id}>
            <a
              href={`#${item.id}`}
              aria-current={active === item.id ? 'location' : undefined}
              dangerouslySetInnerHTML={{ __html: item.title }}
            />
          </li>
        ))}
      </ul>
    </nav>
  )
}
