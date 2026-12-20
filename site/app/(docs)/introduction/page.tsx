import type { Metadata } from 'next'
import { DocPage, docMetadata } from '../../../components/doc-page'

// docs/README.md, the documentation's introduction
export function generateMetadata(): Promise<Metadata> {
  return docMetadata('index')
}

export default function Introduction(): Promise<React.ReactElement> {
  return DocPage({ slug: 'index' })
}
