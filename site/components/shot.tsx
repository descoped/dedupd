import { readdirSync } from 'node:fs'
import { join } from 'node:path'

// A picture of the app from docs/images, with the smaller AVIF and WebP copies
// krantho made at build time (public/_krantho/images), as a <picture>. The
// widths differ per picture (none is wider than the original), so they are
// read from the folder.
const copies = join(process.cwd(), 'public', '_krantho', 'images', 'images')

function widths(name: string, type: 'avif' | 'webp'): number[] {
  try {
    return readdirSync(copies)
      .map((file) => new RegExp(`^${name}-(\\d+)\\.${type}$`).exec(file)?.[1])
      .filter((w): w is string => w !== undefined)
      .map(Number)
      .sort((a, b) => a - b)
  } catch {
    return []
  }
}

const srcset = (name: string, type: 'avif' | 'webp'): string =>
  widths(name, type)
    .map((w) => `/_krantho/images/images/${name}-${w}.${type} ${w}w`)
    .join(', ')

/** One picture of the app, in a window frame; `priority` loads it at once (the page's first picture) */
export function Shot({
  name,
  alt,
  width,
  height,
  sizes,
  crop,
  priority = false,
}: Readonly<{
  name: string
  alt: string
  width: number
  height: number
  sizes: string
  /** Show part of the picture: its width over the height to show, and where the part sits (CSS object-position) */
  crop?: { ratio: number; position: string }
  priority?: boolean
}>): React.ReactElement {
  const avif = srcset(name, 'avif')
  const webp = srcset(name, 'webp')
  return (
    <picture className="shot">
      {avif && <source type="image/avif" srcSet={avif} sizes={sizes} />}
      {webp && <source type="image/webp" srcSet={webp} sizes={sizes} />}
      <img
        src={`/images/${name}.png`}
        alt={alt}
        width={width}
        height={height}
        style={crop ? { aspectRatio: String(crop.ratio), objectFit: 'cover', objectPosition: crop.position } : undefined}
        loading={priority ? 'eager' : 'lazy'}
        decoding={priority ? 'sync' : 'async'}
        {...(priority ? { fetchPriority: 'high' as const } : {})}
      />
    </picture>
  )
}
