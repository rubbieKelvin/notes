import type { Editor } from '@tiptap/core'
import { reactive, ref } from 'vue'
import type * as Y from 'yjs'
import { api, errorText } from '../api'

export type AiChatMessage = {
  id: string
  role: 'user' | 'assistant'
  contentMd: string
  agent?: string
}

export type AiChatThread = {
  id: string
  title: string
  messages: AiChatMessage[]
}

export type OpenChatRequest = {
  id: string
  kind: 'margin' | 'marker'
  focusInput?: boolean
  nonce: number
}

// Transient request/UI state; never persisted in Yjs.
export const pendingChats = reactive(new Set<string>())
export const failedChats = reactive(new Map<string, string>())
export const openChatRequest = ref<OpenChatRequest | null>(null)
let openNonce = 0

export function requestOpenAiChat(id: string, kind: 'margin' | 'marker', focusInput = false) {
  openChatRequest.value = { id, kind, focusInput, nonce: ++openNonce }
}

export function aiChatsOf(ydoc: Y.Doc) {
  return ydoc.getMap<AiChatThread>('aiChats')
}

export function getThread(
  ydoc: Y.Doc | null | undefined,
  id: string,
  legacy?: { note?: string; agent?: string },
): AiChatThread {
  const existing = ydoc ? aiChatsOf(ydoc).get(id) : undefined
  if (existing) return existing
  if (legacy?.note) {
    return {
      id,
      title: '',
      messages: [{ id: 'legacy', role: 'assistant', contentMd: legacy.note, agent: legacy.agent }],
    }
  }
  return { id, title: '', messages: [] }
}

export function setMarkerTitle(editor: Editor, id: string, title: string) {
  let targetPos = -1
  let targetAttrs: Record<string, unknown> | null = null
  editor.state.doc.descendants((node, pos) => {
    if (node.type.name === 'aiMarker' && node.attrs.id === id) {
      targetPos = pos
      targetAttrs = { ...node.attrs, title }
      return false
    }
  })
  if (targetPos >= 0 && targetAttrs) {
    const tr = editor.state.tr.setNodeMarkup(targetPos, undefined, targetAttrs)
    tr.setMeta('addToHistory', false)
    editor.view.dispatch(tr)
  }
}

export function removeMarker(editor: Editor, ydoc: Y.Doc | null | undefined, id: string) {
  let range: { from: number; to: number } | null = null
  editor.state.doc.descendants((node, pos) => {
    if (node.type.name === 'aiMarker' && node.attrs.id === id) {
      range = { from: pos, to: pos + node.nodeSize }
      return false
    }
  })
  if (range) {
    editor.chain().focus().deleteRange(range).run()
  }
  if (ydoc) aiChatsOf(ydoc).delete(id)
  failedChats.delete(id)
}

export function deleteThread(ydoc: Y.Doc | null | undefined, id: string) {
  if (ydoc) aiChatsOf(ydoc).delete(id)
  failedChats.delete(id)
}

export async function sendChatMessage(opts: {
  editor: Editor
  ydoc: Y.Doc | null | undefined
  id: string
  kind: 'margin' | 'marker'
  userText?: string
  selectedText?: string
  context?: string
  onMarginReply?: (note: string, agent: string) => void
}) {
  const { editor, ydoc, id, kind, userText, selectedText, context, onMarginReply } = opts
  const map = ydoc ? aiChatsOf(ydoc) : null
  const current = getThread(ydoc, id)
  const messages = [...current.messages]

  const trimmed = userText?.trim()
  if (trimmed) {
    messages.push({ id: crypto.randomUUID(), role: 'user', contentMd: trimmed })
    map?.set(id, { ...current, messages })
  }

  pendingChats.add(id)
  failedChats.delete(id)

  try {
    const needTitle = kind === 'marker' && !current.title
    const res = await api<{ reply: string; title?: string | null; agent_id: string }>('/v1/ai/chat', {
      body: {
        messages: messages.map((m) => ({ role: m.role, content: m.contentMd })),
        selected_text: selectedText || undefined,
        context: context || undefined,
        need_title: needTitle,
      },
    })
    const nextMessages: AiChatMessage[] = [
      ...messages,
      { id: crypto.randomUUID(), role: 'assistant', contentMd: res.reply, agent: res.agent_id },
    ]
    const nextTitle = res.title?.trim() || current.title
    map?.set(id, { id, title: nextTitle, messages: nextMessages })
    if (kind === 'marker' && res.title?.trim()) {
      setMarkerTitle(editor, id, res.title.trim())
    }
    if (kind === 'margin' && onMarginReply) {
      onMarginReply(res.reply, res.agent_id)
    }
  } catch (e) {
    failedChats.set(id, errorText(e))
  } finally {
    pendingChats.delete(id)
  }
}
