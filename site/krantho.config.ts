import { defineKranthoConfig } from '@krantho/config'

/**
 * The product site. Its pages are in content/. The Pages workflow sets
 * KRANTHO_SITE_BASE_URL to the address Pages serves the site at; its path is
 * the path every page is served under.
 */
export default defineKranthoConfig({
  site: {
    domain: 'localhost',
    name: 'dedupd',
    description:
      'dedupd is a macOS app that stores each model from Hugging Face or ModelScope once and shares the files with Ollama, LM Studio, MLX and llama.cpp through APFS clones.',
    language: 'en',
    baseUrl: 'http://localhost:3000',
  },
  // The folder whose git history dates each page
  paths: { contentDir: 'content/pages' },
  // The markdown files are the content: no database, every page written at build
  persistence: { provider: 'filesystem' },
  cache: { pages: 'none' },
  // The pages hold names such as org/repo@revision: no @field substitution
  content: { atNotation: false },
  // The structured data each page carries
  seo: { identity: 'SoftwareApplication', collections: { pages: ['WebPage'] } },
})
