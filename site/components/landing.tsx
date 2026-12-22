import Link from 'next/link'
import type { Home } from '../content/home-types'
import { downloadHref } from '../lib/download'
import { DiskDial, Instrument } from './dial'
import { Shot } from './shot'

// The landing page: a hero and five sections, each one thing dedupd does for
// the reader. The words are in content/home.ts; this decides how they look.

/** The same model held by each app, and held once */
function Example({ example }: Readonly<{ example: Home['save']['example'] }>): React.ReactElement {
  const total = example.gb * example.apps.length
  return (
    <figure className="example panel">
      <div>
        <p className="readout">Without dedupd</p>
        <DiskDial used={total} scale={total} warm />
        <dl>
          {example.apps.map((app) => (
            <div key={app}>
              <dt>{app}</dt>
              <dd>{example.gb} GB copy</dd>
            </div>
          ))}
        </dl>
      </div>
      <div>
        <p className="readout">With dedupd</p>
        <DiskDial used={example.gb} scale={total} />
        <dl>
          {example.apps.map((app) => (
            <div key={app}>
              <dt>{app}</dt>
              <dd>APFS clone</dd>
            </div>
          ))}
        </dl>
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
          <li key={step.title} role="listitem" className="panel">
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
  const { hero, save, find, security, fit, keep } = home
  return (
    <>
      <section className="hero">
        <div className="hero-text">
          <h1>
            {hero.title.map((line) => (
              <span key={line}>{line} </span>
            ))}
          </h1>
          <p className="hero-lead">{hero.lead}</p>
          <div className="hero-actions">
            <a className="button" href={download}>
              {hero.primary}
            </a>
            <Link className="button button-quiet" href={hero.secondary.href}>
              {hero.secondary.label}
            </Link>
          </div>
          <p className="hero-note">{hero.note}</p>
        </div>
        <Instrument apps={hero.dial} />
        <div className="hero-shot">
          <Shot
            name="library"
            alt="The dedupd app's Library screen: five models, which apps hold each one, and whether each runs on this Mac"
            width={2880}
            height={1720}
            sizes="(min-width: 1900px) 64vw, (min-width: 76rem) 73rem, 94vw"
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

      <section className="part part-wide feature-flip" id="models">
        <div className="part-text">
          <h2>{find.heading}</h2>
          {find.paragraphs.map((text) => (
            <p key={text}>{text}</p>
          ))}
          <p>
            <Link href={find.link.href}>{find.link.label}</Link>
          </p>
        </div>
        <Shot
          name="library-editions"
          alt="The Library screen: a model with a GGUF and an MLX edition in one row, the edition that Bionic and Ollama can both use, and the space freed by deleting the other"
          width={1440}
          height={860}
          sizes="(min-width: 1900px) 34vw, (min-width: 76rem) 40rem, 94vw"
          crop={{ ratio: 1440 / 700, position: '50% 0%' }}
        />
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
          <p>
            <Link href={fit.link.href}>{fit.link.label}</Link>
          </p>
        </div>
        <Shot
          name="discover"
          alt="The Discover screen with its Source menu: models from Hugging Face, each marked as running on this Mac or tight, with the apps it can go into"
          width={2880}
          height={1720}
          sizes="(min-width: 1900px) 34vw, (min-width: 76rem) 40rem, 94vw"
          crop={{ ratio: 1440 / 700, position: '50% 0%' }}
        />
      </section>

      <section className="part part-narrow" id="keep">
        <h2>{keep.heading}</h2>
        {keep.paragraphs.map((text) => (
          <p key={text}>{text}</p>
        ))}
        <p>
          <Link href={keep.link.href}>{keep.link.label}</Link>
        </p>
      </section>
    </>
  )
}
