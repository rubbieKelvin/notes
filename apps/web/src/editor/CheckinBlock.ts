import { Node, VueNodeViewRenderer, mergeAttributes } from '@tiptap/vue-3'
import CheckinBlockView from './CheckinBlockView.vue'

declare module '@tiptap/core' {
  interface Commands<ReturnType> {
    checkin: { insertCheckin: () => ReturnType }
  }
}

export type CheckinBlockOptions = { docId: string; readOnly: boolean }

export const CheckinBlock = Node.create<CheckinBlockOptions>({
  name: 'checkin',
  group: 'block',
  atom: true,
  draggable: true,
  addOptions: () => ({ docId: '', readOnly: false }),
  addAttributes: () => ({
    checkinId: {
      default: null,
      parseHTML: (el) => el.getAttribute('data-checkin-id'),
      renderHTML: (a) => (a.checkinId ? { 'data-checkin-id': a.checkinId } : {}),
    },
    title: {
      default: 'My Check-in',
      parseHTML: (el) => el.getAttribute('data-title') ?? 'My Check-in',
      renderHTML: (a) => ({ 'data-title': a.title ?? 'My Check-in' }),
    },
  }),
  parseHTML: () => [{ tag: 'div[data-type="checkin"]' }],
  renderHTML: ({ HTMLAttributes }) => ['div', mergeAttributes(HTMLAttributes, { 'data-type': 'checkin' })],
  addCommands() {
    return {
      insertCheckin: () => ({ commands }) =>
        commands.insertContent({
          type: this.name,
          attrs: { checkinId: crypto.randomUUID(), title: 'My Check-in' },
        }),
    }
  },
  addNodeView: () => VueNodeViewRenderer(CheckinBlockView),
})
