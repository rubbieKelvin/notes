import { api } from '../api'

export type LinkPreview = {
  url: string
  title: string
  description: string
  image: string
  siteName: string
  icon: string
}

export type EmbedInfo = {
  provider: string
  embedUrl: string
  aspect?: string
}

const cache = new Map<string, Promise<LinkPreview | null>>()

/** Fetches link metadata from `/v1/links/preview`, caching results per URL for the session. */
export function fetchLinkPreview(url: string): Promise<LinkPreview | null> {
  if (!/^https?:\/\//i.test(url)) return Promise.resolve(null)
  let p = cache.get(url)
  if (!p) {
    p = api<LinkPreview>(`/v1/links/preview?url=${encodeURIComponent(url)}`).catch(() => null)
    cache.set(url, p)
  }
  return p
}

export function linkHost(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, '')
  } catch {
    return url
  }
}

/** Derives a safe iframe embed URL for common providers, or null if not embeddable. */
export function deriveEmbed(raw: string): EmbedInfo | null {
  let u: URL
  try {
    u = new URL(raw)
  } catch {
    return null
  }
  if (u.protocol !== 'https:' && u.protocol !== 'http:') return null
  const host = u.hostname.replace(/^www\./, '').toLowerCase()
  const path = u.pathname

  if (host === 'youtu.be') {
    const id = path.slice(1).split('/')[0]
    if (id) return { provider: 'YouTube', embedUrl: `https://www.youtube-nocookie.com/embed/${encodeURIComponent(id)}` }
  }
  if (host === 'youtube.com' || host === 'm.youtube.com' || host === 'youtube-nocookie.com') {
    const v = u.searchParams.get('v')
    const seg = path.match(/^\/(?:embed|shorts|live)\/([^/?#]+)/)?.[1]
    const id = v || seg
    if (id) return { provider: 'YouTube', embedUrl: `https://www.youtube-nocookie.com/embed/${encodeURIComponent(id)}` }
  }
  if (host === 'vimeo.com') {
    const id = path.match(/^\/(\d+)/)?.[1]
    if (id) return { provider: 'Vimeo', embedUrl: `https://player.vimeo.com/video/${id}` }
  }
  if (host === 'loom.com') {
    const id = path.match(/^\/share\/([a-zA-Z0-9]+)/)?.[1]
    if (id) return { provider: 'Loom', embedUrl: `https://www.loom.com/embed/${id}` }
  }
  if (host === 'figma.com' && /^\/(file|design|board|proto)\//.test(path)) {
    return { provider: 'Figma', embedUrl: `https://www.figma.com/embed?embed_host=opennotes&url=${encodeURIComponent(u.toString())}` }
  }
  if (host === 'codepen.io') {
    const m = path.match(/^\/([^/]+)\/(?:pen|full)\/([^/?#]+)/)
    if (m) return { provider: 'CodePen', embedUrl: `https://codepen.io/${encodeURIComponent(m[1])}/embed/${encodeURIComponent(m[2])}?default-tab=result` }
  }
  if (host === 'open.spotify.com') {
    const m = path.match(/^\/(track|album|playlist|episode|show)\/([a-zA-Z0-9]+)/)
    if (m) {
      return {
        provider: 'Spotify',
        embedUrl: `https://open.spotify.com/embed/${m[1]}/${m[2]}`,
        aspect: m[1] === 'track' || m[1] === 'episode' ? '152px' : '352px',
      }
    }
  }
  return null
}
