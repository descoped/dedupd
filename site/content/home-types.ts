// The words of the home page. Five sections, each a thing dedupd does for the
// reader; components/landing.tsx decides how they look.

export interface Step {
  heading: string
  text: string
}

export interface PageLink {
  label: string
  href: string
}

export interface Home {
  hero: { title: string[]; dial: [string, string, string, string]; lead: string; primary: string; secondary: PageLink; note: string }
  save: {
    heading: string
    paragraphs: string[]
    steps: Step[]
    example: { gb: number; apps: string[]; caption: string }
  }
  find: { heading: string; paragraphs: string[]; link: PageLink }
  security: {
    heading: string
    paragraphs: string[]
    checks: { title: string; text: string }[]
    caption: string
    link: PageLink
  }
  fit: { heading: string; paragraphs: string[]; link: PageLink }
  keep: { heading: string; paragraphs: string[]; link: PageLink }
}
