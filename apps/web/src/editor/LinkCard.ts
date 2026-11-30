import { Node, mergeAttributes } from '@tiptap/core'
import { VueNodeViewRenderer } from '@tiptap/vue-3'
import LinkCardView from './LinkCardView.vue'

const attr = (name: string, fallback = '') => ({
  default: fallback,
  parseHTML: (el: HTMLElement) => el.getAttribute(`data-${name}`) ?? fallback,
  renderHTML: (a: Record<string, string>) => (a[name] ? { [`data-${name}`]: a[name] } : {}),
})

/** A link rendered either as a rich bookmark card or an inline embed (YouTube, Figma, Loom, …). */
export const LinkCard = Node.create({
  name: 'linkCard',
  group: 'block',
  atom: true,
  selectable: true,
  draggable: true,
  addAttributes: () => ({
    url: attr('url'),
    mode: attr('mode', 'bookmark'),
    title: attr('title'),
    description: attr('description'),
    image: attr('image'),
    siteName: attr('site-name'),
    icon: attr('icon'),
  }),
  parseHTML: () => [{ tag: 'div[data-type="link-card"]' }],
  renderHTML: ({ HTMLAttributes }) => ['div', mergeAttributes(HTMLAttributes, { 'data-type': 'link-card' })],
  addNodeView: () => VueNodeViewRenderer(LinkCardView),
})
