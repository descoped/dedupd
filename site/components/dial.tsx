// The app icon's instrument (macos-app/Dedupd/AppIcon.icon), drawn with the
// icon's own geometry: 60 ticks, a thin ring, four arcs and the monogram, in a
// square of 1024 with the centre at 512.

const at = (angle: number, radius: number): string => {
  const turn = ((angle - 90) * Math.PI) / 180
  return `${(512 + radius * Math.cos(turn)).toFixed(1)} ${(512 + radius * Math.sin(turn)).toFixed(1)}`
}

/** An arc from one angle to another, clockwise, or back when the second is smaller; 0 is up */
const arc = (from: number, to: number, radius: number): string =>
  `M${at(from, radius)}A${radius} ${radius} 0 0 ${to > from ? 1 : 0} ${at(to, radius)}`

const tick = (angle: number, inner: number, outer: number): string => `M${at(angle, inner)}L${at(angle, outer)}`

function Ticks(): React.ReactElement {
  const every = Array.from({ length: 60 }, (_, i) => i)
  return (
    <g className="dial-ticks">
      <path strokeWidth="6" d={every.filter((i) => i % 5 === 0).map((i) => tick(i * 6, 392, 420)).join('')} />
      <path strokeWidth="3" d={every.filter((i) => i % 5 !== 0).map((i) => tick(i * 6, 404, 420)).join('')} />
    </g>
  )
}

/** The icon's dial with the store at its centre and one app on each of its four arcs */
export function Instrument({ apps }: Readonly<{ apps: [string, string, string, string] }>): React.ReactElement {
  return (
    <svg className="dial" viewBox="60 60 904 904" role="img" aria-label={`One stored model, shared with ${apps.join(', ')}`}>
      <defs>
        <radialGradient id="dial-glow">
          <stop offset="0" stopColor="#2fb8ff" stopOpacity="0.5" />
          <stop offset="0.55" stopColor="#1a6dff" stopOpacity="0.14" />
          <stop offset="1" stopColor="#0a2a66" stopOpacity="0" />
        </radialGradient>
        <linearGradient id="dial-glass" gradientUnits="userSpaceOnUse" x1="0" y1="165" x2="0" y2="859">
          <stop offset="0" stopColor="#ccf7ff" />
          <stop offset="0.62" stopColor="#1cc6fb" />
          <stop offset="1" stopColor="#00a8f5" />
        </linearGradient>
        {/* The monogram's glow, as an SVG filter: Safari draws no CSS drop-shadow on a part of an SVG */}
        <filter id="dial-halo" filterUnits="userSpaceOnUse" x="200" y="40" width="624" height="944">
          <feDropShadow dx="0" dy="0" stdDeviation="26" floodColor="#1cb8ff" floodOpacity="0.7" />
        </filter>
        {/* The names follow the arcs; the lower two run the other way, so they are not upside down */}
        <path id="dial-name-0" d={arc(280, 350, 283)} />
        <path id="dial-name-1" d={arc(10, 80, 283)} />
        <path id="dial-name-2" d={arc(170, 100, 305)} />
        <path id="dial-name-3" d={arc(260, 190, 305)} />
      </defs>
      <circle cx="512" cy="512" r="440" fill="url(#dial-glow)" />
      <Ticks />
      <g className="dial-sweep">
        {Array.from({ length: 14 }, (_, i) => (
          <path key={i} strokeWidth="4" opacity={(1 - i / 14) ** 1.6} d={tick(-i * 6, 398, 420)} />
        ))}
      </g>
      <circle className="dial-ring" cx="512" cy="512" r="330" />
      {apps.map((app, i) => (
        <g key={app} className="dial-app" style={{ animationDelay: `${i * 1.5}s` }}>
          <path d={arc([282, 12, 102, 192][i], [348, 78, 168, 258][i], 250)} />
          <text>
            <textPath href={`#dial-name-${i}`} startOffset="50%">
              {app}
            </textPath>
          </text>
        </g>
      ))}
      <g className="dial-monogram" fill="url(#dial-glass)" filter="url(#dial-halo)">
        <path
          fillRule="evenodd"
          d="M360 512a152 152 0 1 0 304 0a152 152 0 1 0 -304 0zM404 512a108 108 0 1 0 216 0a108 108 0 1 0 -216 0z"
        />
        <rect x="360" y="360" width="44" height="499" rx="22" />
        <rect x="620" y="165" width="44" height="499" rx="22" />
      </g>
    </svg>
  )
}

/** The upper edge of the dial, large, over the heading of a page */
export function DialBackdrop(): React.ReactElement {
  const every = Array.from({ length: 180 }, (_, i) => i)
  return (
    <svg className="dial-backdrop" viewBox="60 60 904 904" aria-hidden="true">
      <path strokeWidth="1.6" d={every.filter((i) => i % 5 === 0).map((i) => tick(i * 2, 437, 447)).join('')} />
      <path strokeWidth="0.8" d={every.filter((i) => i % 5 !== 0).map((i) => tick(i * 2, 442, 447)).join('')} />
    </svg>
  )
}

/** Disk use on a dial where each tick is one GB: `used` of `scale` are lit */
export function DiskDial({ used, scale, warm }: Readonly<{ used: number; scale: number; warm?: boolean }>): React.ReactElement {
  const step = 360 / scale
  const halo = warm ? 'gauge-halo-warm' : 'gauge-halo'
  const ticks = (from: number, to: number) =>
    Array.from({ length: to - from }, (_, i) => tick((from + i + 0.5) * step, 372, 440)).join('')
  return (
    <svg className={warm ? 'gauge gauge-warm' : 'gauge'} viewBox="50 50 924 924" role="img" aria-label={`${used} GB of disk`}>
      <defs>
        <filter id={halo} filterUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024">
          <feDropShadow dx="0" dy="0" stdDeviation="16" floodColor={warm ? '#ff8c28' : '#1cb8ff'} floodOpacity="0.8" />
        </filter>
      </defs>
      <path className="gauge-rest" d={ticks(used, scale)} />
      <path className="gauge-used" filter={`url(#${halo})`} d={ticks(0, used)} />
      <circle className="dial-ring" cx="512" cy="512" r="318" />
      <text x="512" y="548" className="gauge-number">
        {used}
      </text>
      <text x="512" y="650" className="gauge-unit">
        GB on disk
      </text>
    </svg>
  )
}
