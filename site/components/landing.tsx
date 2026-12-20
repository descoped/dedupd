import Link from 'next/link'
import type { Home } from '../content/home-types'
import { downloadHref } from '../lib/download'
import { Shot } from './shot'

// The landing page: a hero and four sections, each one thing dedupd does for
// the reader. The words are in content/home.ts; this decides how they look.

/** The same model held by each app, and held once */
function Example({ example }: Readonly<{ example: Home['save']['example'] }>): React.ReactElement {
  const total = example.gb * example.apps.length
  return (
    <figure className="example">
      <div className="example-case">
        <p className="example-title">Today</p>
        {example.apps.map((app) => (
          <div className="example-row" key={app}>
            <span className="example-app">{app}</span>
            <span className="bar bar-full">{example.gb} GB</span>
          </div>
        ))}
        <p className="example-total">
          <strong>{total} GB</strong> of disk
        </p>
      </div>
      <div className="example-case example-case-after">
        <p className="example-title">With dedupd</p>
        <div className="example-row">
          <span className="example-app">One copy</span>
          <span className="bar bar-full bar-store">{example.gb} GB</span>
        </div>
        {example.apps.map((app) => (
          <div className="example-row" key={app}>
            <span className="example-app">{app}</span>
            <span className="bar bar-clone" role="img" aria-label="the same file, shared" />
          </div>
        ))}
        <p className="example-key">Hatched bars are clones: the same data, shared.</p>
        <p className="example-total">
          <strong>{example.gb} GB</strong> of disk
        </p>
      </div>
      <figcaption>{example.caption}</figcaption>
    </figure>
  )
}

/** The checks a model goes through, in order */
function Checks({ checks, caption }: Readonly<{ checks: Home['security']['checks']; caption: string }>): React.ReactElement {
  return (
    <figure className="checks">
      <ol role="list" aria-label="The checks a model goes through, in order">
        {checks.map((step) => (
          <li key={step.title} role="listitem">
            <strong>
              {step.title}
              <span className="sr-only">: </span>
            </strong>
            <span>{step.text}</span>
          </li>
        ))}
      </ol>
      <figcaption>{caption}</figcaption>
    </figure>
  )
}

export async function Landing({ home }: Readonly<{ home: Home }>): Promise<React.ReactElement> {
  const download = await downloadHref()
  const { hero, save, security, fit, keep, cta } = home
  return (
    <>
      <section className="hero">
        <h1>{hero.title}</h1>
        <p className="hero-lead">{hero.lead}</p>
        <div className="hero-actions">
          <a className="button" href={download}>
            {hero.primary}
          </a>
          <a className="button button-quiet" href="#save">
            {hero.secondary}
          </a>
        </div>
        <p className="hero-note">{hero.note}</p>
        <div className="hero-shot">
          <Shot
            name="library"
            alt="The dedupd app's Library screen: five models, which apps hold each one, and whether each runs on this Mac"
            width={1440}
            height={860}
            sizes="(min-width: 76rem) 70rem, 94vw"
            crop={{ ratio: 1440 / 700, position: '50% 0%' }}
            priority
          />
        </div>
      </section>

      <section className="part part-wide" id="save">
        <div className="part-text">
          <h2>{save.heading}</h2>
          {save.paragraphs.map((text) => (
            <p key={text}>{text}</p>
          ))}
        </div>
        <Example example={save.example} />
        <ol className="steps" role="list">
          {save.steps.map((step, i) => (
            <li key={step.heading}>
              <span className="step-number" aria-hidden="true">
                {i + 1}
              </span>
              <h3>{step.heading}</h3>
              <p>{step.text}</p>
            </li>
          ))}
        </ol>
      </section>

      <section className="part part-wide" id="security">
        <div className="part-text">
          <h2>{security.heading}</h2>
          {security.paragraphs.map((text) => (
            <p key={text}>{text}</p>
          ))}
          <p>
            <Link href={security.link.href}>{security.link.label}</Link>
          </p>
        </div>
        <Checks checks={security.checks} caption={security.caption} />
      </section>

      <section className="part part-wide feature-flip" id="fit">
        <div className="part-text">
          <h2>{fit.heading}</h2>
          {fit.paragraphs.map((text) => (
            <p key={text}>{text}</p>
          ))}
        </div>
        <Shot
          name="discover"
          alt="The Discover screen: models from Hugging Face, each marked as running on this Mac or tight, with the apps it can go into"
          width={1440}
          height={860}
          sizes="(min-width: 76rem) 40rem, 94vw"
          crop={{ ratio: 1440 / 700, position: '50% 0%' }}
        />
      </section>

      <section className="part part-narrow" id="keep">
        <h2>{keep.heading}</h2>
        {keep.paragraphs.map((text) => (
          <p key={text}>{text}</p>
        ))}
      </section>

      <section className="cta">
        <h2>{cta.heading}</h2>
        <p>{cta.text}</p>
        <div className="hero-actions">
          <a className="button" href={download}>
            {cta.button}
          </a>
          <Link className="button button-quiet" href="/introduction/">
            {cta.docs}
          </Link>
        </div>
      </section>
    </>
  )
}
