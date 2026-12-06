import { Mark, mergeAttributes, type Editor } from '@tiptap/core'
import type * as Y from 'yjs'
import { deleteThread, failedChats, markdownToAiSourceContent, pendingChats, requestOpenAiChat, sendChatMessage } from './aiChatStore'

export type Whisper = { id: string; note: string; agent: string; from: number; to: number; text: string }

export const pending = pendingChats
export const failed = failedChats

// FR-1.1: the whisper lives on a mark around the highlighted span, so ProseMirror (and later Yjs)
// keeps it anchored through edits above, below and around it.
export const AiMargin = Mark.create<{ ydoc: Y.Doc | null }>({
  name: 'aiMargin',
  inclusive: false,
  addOptions: () => ({ ydoc: null }),
  addAttributes: () => ({
    id: { default: null, parseHTML: (el) => el.getAttribute('data-whisper-id'), renderHTML: (a) => ({ 'data-whisper-id': a.id }) },
    note: { default: '', parseHTML: (el) => el.getAttribute('data-note') ?? '', renderHTML: (a) => ({ 'data-note': a.note }) },
    agent: { default: '', parseHTML: (el) => el.getAttribute('data-agent') ?? '', renderHTML: (a) => ({ 'data-agent': a.agent }) },
  }),
  parseHTML: () => [{ tag: 'span[data-whisper-id]' }],
  renderHTML: ({ HTMLAttributes }) => ['span', mergeAttributes(HTMLAttributes, { class: 'ai-margin' }), 0],
  addKeyboardShortcuts() {
    return {
      'Mod-k': () => requestWhisper(this.editor, this.options.ydoc),
      Escape: () => {
        const id = this.editor.isActive('aiMargin') && this.editor.getAttributes('aiMargin').id
        return id ? (setWhisper(this.editor, id, null, true, this.options.ydoc), true) : false
      },
    }
  },
})

export function listWhispers(editor: Editor): Whisper[] {
  const byId = new Map<string, Whisper>()
  editor.state.doc.descendants((node, pos) => {
    const m = node.marks.find((m) => m.type.name === 'aiMargin')
    if (!m || !node.isText) return
    const w = byId.get(m.attrs.id)
    if (w) { w.to = pos + node.nodeSize; w.text += node.text }
    else byId.set(m.attrs.id, { id: m.attrs.id, note: m.attrs.note, agent: m.attrs.agent, from: pos, to: pos + node.nodeSize, text: node.text ?? '' })
  })
  return [...byId.values()]
}

/** Update a whisper's attrs, or remove it entirely (null) leaving no trace. */
export function setWhisper(editor: Editor, id: string, attrs: { note: string; agent: string } | null, history = true, ydoc?: Y.Doc | null) {
  const w = listWhispers(editor).find((w) => w.id === id)
  if (!w) return
  const type = editor.schema.marks.aiMargin
  const tr = editor.state.tr.removeMark(w.from, w.to, type)
  if (attrs) tr.addMark(w.from, w.to, type.create({ id, ...attrs }))
  if (!history) tr.setMeta('addToHistory', false)
  editor.view.dispatch(tr)
  if (!attrs) deleteThread(ydoc, id)
  else failedChats.delete(id)
}

export function requestWhisper(editor: Editor, ydoc?: Y.Doc | null) {
  const { to, empty } = editor.state.selection
  if (empty || editor.isActive('aiMargin')) return false
  const id = crypto.randomUUID()
  editor.chain().setMark('aiMargin', { id, note: '', agent: '' }).setTextSelection(to).run()
  setTimeout(() => requestOpenAiChat(id, 'margin', true), 0)
  void fetchNote(editor, id, ydoc)
  return true
}

export async function fetchNote(editor: Editor, id: string, ydoc?: Y.Doc | null) {
  const w = listWhispers(editor).find((w) => w.id === id)
  if (!w) return
  await sendChatMessage({
    editor,
    ydoc,
    id,
    kind: 'margin',
    selectedText: w.text,
    context: editor.state.doc.resolve(w.from).parent.textContent,
    onMarginReply: (note, agent) => setWhisper(editor, id, { note, agent }, false),
  })
}

/** FR-1.3 "Insert Below as Quote": promote an AI reply into the flow as an attributed block. */
export function promoteWhisper(editor: Editor, id: string, noteOverride?: string, agentOverride?: string, ydoc?: Y.Doc | null) {
  const w = listWhispers(editor).find((w) => w.id === id)
  const note = noteOverride ?? w?.note
  if (!w || !note) return
  const after = editor.state.doc.resolve(w.to).after(1)
  setWhisper(editor, id, null, true, ydoc)
  editor.chain().insertContentAt(after, {
    type: 'aiSource', attrs: { agent: agentOverride ?? w.agent, provenance: 'ai_agent' },
    content: markdownToAiSourceContent(editor, note),
  }).run()
}
