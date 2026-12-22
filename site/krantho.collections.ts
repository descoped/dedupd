import { join } from 'node:path'
import { defineCollection, defineDocumentArchetype } from '@krantho/schema'
import { z } from 'zod'

// The site's pages: one markdown file each in content/pages, served at
// /<file name>/. home.md holds the home page's title and description only; its
// words are in content/home.ts. The technical reference in ../docs is read on
// GitHub and is not part of the site.
const pages = defineCollection({
  name: 'pages',
  source: 'filesystem',
  directory: join(process.cwd(), 'content', 'pages'),
  indexFile: 'home.md',
  path: '/:slug/',
  archetype: defineDocumentArchetype({
    id: 'site/pages',
    label: 'Pages',
    fields: z.object({
      title: z.string().describe('The name in the menu and the browser tab'),
      description: z.string().describe('For search engines and llms.txt'),
      headline: z.string().describe('The heading at the top of the page'),
      lead: z.string().describe('The paragraph under it'),
      order: z.number().describe('The place in the menu'),
    }),
  }),
})

export const collections = { pages }
