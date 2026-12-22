import type { Section } from '../lib/sections'

interface Props {
  section: Section
  release: NonNullable<Section['release']>
}

/** One release on the timeline of What's new: its version and date, and what it brings */
export function Release({ section, release }: Readonly<Props>): React.ReactElement {
  return (
    <section className="release" id={section.id}>
      <div className="release-when">
        <span className="release-version">v{release.version}</span>
        <time dateTime={isoDate(release.date)}>{release.date}</time>
      </div>
      <div className="release-what">
        <h2 dangerouslySetInnerHTML={{ __html: section.title }} />
        <div className="prose" dangerouslySetInnerHTML={{ __html: section.html }} />
        <a className="release-link" href={`https://github.com/descoped/dedupd/releases/tag/v${release.version}`}>
          Release notes for {release.version}
        </a>
      </div>
    </section>
  )
}

/** `December 20, 2026` as `2026-12-20`; a date that cannot be read stops the build */
function isoDate(date: string): string {
  return new Date(`${date} UTC`).toISOString().slice(0, 10)
}
