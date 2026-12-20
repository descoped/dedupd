import Link from 'next/link'
import type { Home } from '../content/home-types'
import { downloadHref } from '../lib/download'
import { Shot } from './shot'

// The landing page. The words are in content/home.ts; this decides how they
// look. Each part is one row of the page and answers one question.

const shots: Record<
  Home['tour'][number]['id'],
  { name: string; alt: string; width: number; height: number; crop?: { ratio: number; position: string } }
> = {
  download: {
    name: 'downloads',
    alt: 'The Downloads screen: a model downloading, one waiting, one that needs attention and one finished',
    width: 2880,
    height: 1720,
    crop: { ratio: 2880 / 1300, position: '50% 0%' },
  },
  fit: {
    name: 'discover',
    alt: 'The Discover screen: models from Hugging Face, each marked as running on this Mac or tight, with the apps it can go into',
    width: 1440,
    height: 860,
    crop: { ratio: 1440 / 700, position: '50% 0%' },
  },
  safe: { name: '', alt: '', width: 0, height: 0 },
  keep: {
    name: 'archive',
    alt: 'The archive dialog of the app: what will happen to one model before it is moved to another disk',
    width: 1440,
    height: 860,
    crop: { ratio: 1440 / 560, position: '50% 45%' },
  },
  control: {
    name: 'menu-panel',
    alt: 'The dedupd menu bar panel: downloads in progress, the size of the store and how much of it the apps share',
    width: 680,
    height: 800,
  },
}

/** The example in numbers: the same model held by each app, and held once */
function Example({ example }: Readonly<{ example: Home['problem']['example'] }>): React.ReactElement {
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
      <figcaption>
        {example.caption}
      </figcaption>
    </figure>
  )
}

/** The checks a model goes through, as a sequence; the words are the figure's own labels */
function Checks(): React.ReactElement {
  const steps = [
    { title: 'Before the download', text: 'File names, file layout, chat template, Hugging Face’s own scan' },
    { title: 'The files are fetched', text: 'Each one is checked against its checksum' },
    { title: 'After the download', text: 'The same look again, and your virus scanner if you set one up' },
    { title: 'Activated in your apps', text: 'Only when nothing forbidden was found' },
  ]
  return (
    <figure className="checks">
      <ol role="list" aria-label="The checks a model goes through, in order">
        {steps.map((step) => (
          <li key={step.title} role="listitem">
            <strong>
              {step.title}
              <span className="sr-only">: </span>
            </strong>
            <span>{step.text}</span>
          </li>
        ))}
      </ol>
      <figcaption>A model with a forbidden finding waits where it is. Nothing is placed in an app until you decide.</figcaption>
    </figure>
  )
}

export async function Landing({ home }: Readonly<{ home: Home }>): Promise<React.ReactElement> {
  const download = await downloadHref()
  const { hero, problem, how, tour, apps, cli, status, cta } = home
  return (
    <>
      <section className="hero">
        <p className="eyebrow">{hero.eyebrow}</p>
        <h1>{hero.title}</h1>
        <p className="hero-lead">{hero.lead}</p>
        <div className="hero-actions">
          <a className="button" href={download}>
            {hero.primary}
          </a>
          <a className="button button-quiet" href="#how">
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

      <section className="part part-wide" id="why">
        <div className="part-text">
          <h2>{problem.heading}</h2>
          {problem.paragraphs.map((text) => (
            <p key={text}>{text}</p>
          ))}
        </div>
        <Example example={problem.example} />
      </section>

      <section className="part" id="how">
        <div className="part-head">
          <h2>{how.heading}</h2>
          <p>{how.intro}</p>
        </div>
        <ol className="steps" role="list">
          {how.steps.map((step, i) => (
            <li key={step.heading}>
              <span className="step-number" aria-hidden="true">
                {i + 1}
              </span>
              <h3>{step.heading}</h3>
              <p>{step.text}</p>
            </li>
          ))}
        </ol>
        <p className="aside">{how.clone}</p>
      </section>

      <div id="tour">
        {tour.map((item, i) => {
          const shot = shots[item.id]
          return (
            <section className={`part part-wide feature${i % 2 ? ' feature-flip' : ''}`} key={item.id} id={item.id}>
              <div className="part-text">
                <h2>{item.heading}</h2>
                {item.paragraphs.map((text) => (
                  <p key={text}>{text}</p>
                ))}
                <p className="detail">{item.detail}</p>
              </div>
              {item.id === 'safe' ? (
                <Checks />
              ) : (
                <Shot
                  name={shot.name}
                  alt={shot.alt}
                  width={shot.width}
                  height={shot.height}
                  sizes="(min-width: 76rem) 40rem, 94vw"
                  crop={shot.crop}
                />
              )}
            </section>
          )
        })}
      </div>

      <section className="part" id="apps">
        <div className="part-head">
          <h2>{apps.heading}</h2>
          <p>{apps.intro}</p>
        </div>
        <dl className="apps">
          {apps.items.map((item) => (
            <div key={item.name}>
              <dt>{item.name}</dt>
              <dd>{item.text}</dd>
            </div>
          ))}
        </dl>
      </section>

      <section className="part part-wide" id="cli">
        <div className="part-text">
          <h2>{cli.heading}</h2>
          {cli.paragraphs.map((text) => (
            <p key={text}>{text}</p>
          ))}
        </div>
        <div className="terminal" role="region" aria-label="Command line examples" tabIndex={0}>
          {cli.commands.map((c) => (
            <div key={c.cmd}>
              <p className="terminal-note"># {c.explains}</p>
              <code className="terminal-cmd">$ {c.cmd}</code>
            </div>
          ))}
        </div>
      </section>

      <section className="part part-wide" id="status">
        <div className="part-text">
          <h2>{status.heading}</h2>
          {status.paragraphs.map((text) => (
            <p key={text}>{text}</p>
          ))}
        </div>
        <div className="needs">
          <h3>What it needs</h3>
          <ul>
            {status.requirements.map((text) => (
              <li key={text}>{text}</li>
            ))}
          </ul>
          <h3>Planned</h3>
          <p>{status.planned}</p>
          <p>
            <Link href="/roadmap/">The roadmap</Link> says what is decided and what is open.
          </p>
        </div>
      </section>

      <section className="cta">
        <h2>{cta.heading}</h2>
        <p>{cta.text}</p>
        <a className="button" href={download}>
          {cta.button}
        </a>
      </section>
    </>
  )
}
