import { Node, mergeAttributes } from '@tiptap/core'
import { Plugin, PluginKey } from '@tiptap/pm/state'
import { VueNodeViewRenderer } from '@tiptap/vue-3'
import { deriveEmbed } from './links'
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
  addProseMirrorPlugins() {
    const type = this.type
    return [
      new Plugin({
        key: new PluginKey('linkCardPaste'),
        props: {
          handlePaste(view, event) {
            const { selection } = view.state
            if (!selection.empty || selection.$from.parent.type.spec.code) return false
            const text = event.clipboardData?.getData('text/plain')?.trim() ?? ''
            if (!/^https?:\/\/\S+$/i.test(text) || !deriveEmbed(text)) return false
            const node = type.create({ url: text, mode: 'embed' })
            const { $from } = selection
            const tr = $from.parent.type.name === 'paragraph' && $from.parent.content.size === 0 && $from.depth >= 1
              ? view.state.tr.replaceWith($from.before(1), $from.after(1), node)
              : view.state.tr.replaceSelectionWith(node)
            view.dispatch(tr)
            return true
          },
        },
      }),
    ]
  },
})
