// The shape of the landing page's copy (content/home.ts). The words live there;
// components/landing.tsx decides how they look.

export interface Home {
  hero: { eyebrow: string; title: string; lead: string; primary: string; secondary: string; note: string }
  problem: {
    heading: string
    paragraphs: string[]
    example: { model: string; gb: number; apps: string[]; caption: string }
  }
  how: { heading: string; intro: string; steps: { heading: string; text: string }[]; clone: string }
  tour: { id: 'download' | 'fit' | 'safe' | 'keep' | 'control'; heading: string; paragraphs: string[]; detail: string }[]
  apps: { heading: string; intro: string; items: { name: string; text: string }[] }
  cli: { heading: string; paragraphs: string[]; commands: { cmd: string; explains: string }[] }
  status: { heading: string; paragraphs: string[]; requirements: string[]; planned: string }
  cta: { heading: string; text: string; button: string }
}
