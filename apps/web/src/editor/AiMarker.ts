import { Node, mergeAttributes } from '@tiptap/core'
import { VueNodeViewRenderer } from '@tiptap/vue-3'
import AiMarkerView from './AiMarkerView.vue'
import { requestOpenAiChat } from './aiChatStore'

declare module '@tiptap/core' {
  interface Commands<ReturnType> {
    aiMarker: {
      insertAiMarker: () => ReturnType
    }
  }
}

export const AiMarker = Node.create({
  name: 'aiMarker',
  inline: true,
  group: 'inline',
  atom: true,
  selectable: true,
  addAttributes: () => ({
    id: {
      default: null,
      parseHTML: (el) => el.getAttribute('data-ai-marker-id'),
      renderHTML: (a) => ({ 'data-ai-marker-id': a.id }),
    },
    title: {
      default: '',
      parseHTML: (el) => el.getAttribute('data-title') ?? '',
      renderHTML: (a) => ({ 'data-title': a.title }),
    },
  }),
  parseHTML: () => [{ tag: 'span[data-ai-marker-id]' }],
  renderHTML: ({ HTMLAttributes }) => ['span', mergeAttributes(HTMLAttributes, { class: 'ai-marker' })],
  addNodeView: () => VueNodeViewRenderer(AiMarkerView),
  addCommands() {
    return {
      insertAiMarker: () => ({ commands }) => {
        const id = crypto.randomUUID()
        const ok = commands.insertContent({ type: this.name, attrs: { id, title: '' } })
        if (ok) {
          setTimeout(() => requestOpenAiChat(id, 'marker', true), 0)
        }
        return ok
      },
    }
  },
})
