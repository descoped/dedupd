'use client'

import { useEffect } from 'react'

/** Keeps the page's address at the section being read, so a bookmark or a copied link leads back to it. Shows nothing. */
export function SectionAddress({ ids }: Readonly<{ ids: string[] }>): null {
  const list = ids.join(' ')

  useEffect(() => {
    let current = window.location.hash.slice(1)
    const follow = () => {
      // At the foot of the page the last sections cannot reach the top: a link to one of them stays as it is
      if (window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4) return
      // The last section that has come up under the header; none at the top of the page
      const passed = list.split(' ').filter((id) => (document.getElementById(id)?.getBoundingClientRect().top ?? Infinity) < 120)
      const id = passed.at(-1) ?? ''
      if (id === current) return
      current = id
      window.history.replaceState(window.history.state, '', id ? `#${id}` : window.location.pathname)
    }
    // Once the scrolling has stopped, so a jump to a section is left to finish
    let timer = 0
    const settled = () => {
      window.clearTimeout(timer)
      timer = window.setTimeout(follow, 150)
    }
    window.addEventListener('scroll', settled, { passive: true })
    return () => {
      window.clearTimeout(timer)
      window.removeEventListener('scroll', settled)
    }
  }, [list])

  return null
}
