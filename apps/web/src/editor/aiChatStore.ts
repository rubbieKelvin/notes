import type { Editor, JSONContent } from '@tiptap/core'
import { DOMParser as PMDOMParser } from '@tiptap/pm/model'
import { marked } from 'marked'
import { reactive, ref } from 'vue'
import type * as Y from 'yjs'
import { api, errorText } from '../api'

export type AiChatMessage = {
  id: string
  role: 'user' | 'assistant'
  contentMd: string
  agent?: string
}

export type AiChatSummary = {
  title: string
  bodyMd: string
  agent?: string
}

export type AiChatThread = {
  id: string
  title: string
  messages: AiChatMessage[]
  summary?: AiChatSummary
}

function escapeAttr(s: string) {
  return s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
}

/** Converts Markdown (including $$...$$ block math and $...$ inline math) into Tiptap-ready HTML. */
export function markdownToRichHtml(markdown: string): string {
  const blocks: string[] = []
  const inlines: string[] = []
  const parts = (markdown || '').split(/(```[\s\S]*?```|`[^`\n]+`)/g)
  const prepped = parts
    .map((part, idx) => {
      if (idx % 2 === 1) return part
      return part
        .replace(/\$\$([\s\S]+?)\$\$/g, (_m, tex) => {
          const i = blocks.push(tex.trim()) - 1
          return `\n\n@@AIMATH_B_${i}@@\n\n`
        })
        .replace(/\\\[([\s\S]+?)\\\]/g, (_m, tex) => {
          const i = blocks.push(tex.trim()) - 1
          return `\n\n@@AIMATH_B_${i}@@\n\n`
        })
        .replace(/(?<!\\)\$(?!\d+(?:[.,]\d+)?(?:\s|$))([^\n$]+?)\$/g, (_m, tex) => {
          const i = inlines.push(tex.trim()) - 1
          return `@@AIMATH_I_${i}@@`
        })
        .replace(/\\\(([^\n]+?)\\\)/g, (_m, tex) => {
          const i = inlines.push(tex.trim()) - 1
          return `@@AIMATH_I_${i}@@`
        })
    })
    .join('')

  let html = marked.parse(prepped, { async: false, breaks: true }) as string
  html = html.replace(/<p>@@AIMATH_B_(\d+)@@<\/p>|@@AIMATH_B_(\d+)@@/g, (_m, a, b) => {
    const tex = blocks[Number(a ?? b)] ?? ''
    return `<div data-type="block-math" data-latex="${escapeAttr(tex)}"></div>`
  })
  html = html.replace(/@@AIMATH_I_(\d+)@@/g, (_m, idx) => {
    const tex = inlines[Number(idx)] ?? ''
    return `<span data-type="inline-math" data-latex="${escapeAttr(tex)}"></span>`
  })
  return html
}

export function markdownToAiSourceContent(editor: Editor, markdown: string): JSONContent[] {
  const html = markdownToRichHtml(markdown)
  const wrap = document.createElement('div')
  wrap.innerHTML = html
  const doc = PMDOMParser.fromSchema(editor.schema).parse(wrap)
  const nodes = doc.content.toJSON() as JSONContent[] | null
  return nodes?.length ? nodes : [{ type: 'paragraph', content: [{ type: 'text', text: markdown }] }]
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
    map?.set(id, { ...current, id, title: nextTitle, messages: nextMessages })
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

export async function summarizeThread(opts: {
  editor: Editor
  ydoc: Y.Doc | null | undefined
  id: string
  kind: 'margin' | 'marker'
  selectedText?: string
  context?: string
}): Promise<boolean> {
  const { editor, ydoc, id, kind, selectedText, context } = opts
  const map = ydoc ? aiChatsOf(ydoc) : null
  const current = getThread(ydoc, id)
  if (!current.messages.length) return false

  pendingChats.add(id)
  failedChats.delete(id)
  try {
    const res = await api<{ reply: string; title?: string | null; agent_id: string }>('/v1/ai/chat', {
      body: {
        messages: current.messages.map((m) => ({ role: m.role, content: m.contentMd })),
        selected_text: selectedText || undefined,
        context: context || undefined,
        summarize: true,
        need_title: true,
      },
    })
    const title = res.title?.trim() || current.title || 'Summary'
    map?.set(id, {
      ...current,
      title,
      summary: { title, bodyMd: res.reply, agent: res.agent_id },
    })
    if (kind === 'marker') {
      setMarkerTitle(editor, id, title)
    }
    return true
  } catch (e) {
    failedChats.set(id, errorText(e))
    return false
  } finally {
    pendingChats.delete(id)
  }
}
