<script setup lang="ts">
import { ArrowUp, CornerDownLeft, FileText, MessageSquare, RotateCcw, Sparkles, Trash2, X } from '@lucide/vue'
import type { Editor } from '@tiptap/core'
import { Mathematics } from '@tiptap/extension-mathematics'
import { Placeholder } from '@tiptap/extensions'
import { StarterKit } from '@tiptap/starter-kit'
import { EditorContent, useEditor } from '@tiptap/vue-3'
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import type * as Y from 'yjs'
import { Message, MessageAction, MessageActions, MessageContent } from '@/components/ai-elements/message'
import { Button } from '@/components/ui/button'
import { fetchNote, listWhispers, promoteWhisper, setWhisper } from './AiMargin'
import AiRichMessage from './AiRichMessage.vue'
import {
  aiChatsOf,
  failedChats,
  getThread,
  markdownToAiSourceContent,
  openChatRequest,
  pendingChats,
  removeMarker,
  sendChatMessage,
  summarizeThread,
} from './aiChatStore'

const props = defineProps<{
  editor: Editor
  column: HTMLElement
  ydoc: Y.Doc | null
  readOnly?: boolean
}>()

type Anchor = { id: string; kind: 'margin' | 'marker'; el: HTMLElement }
const active = shallowRef<Anchor | null>(null)
const top = ref(0)
const left = ref(0)
const inputFocused = ref(false)
const pinned = ref(false)
const viewMode = ref<'summary' | 'chat'>('chat')
const threadVersion = ref(0)
const scrollBox = ref<HTMLElement | null>(null)
const hasInput = ref(false)

let hideTimer: ReturnType<typeof setTimeout> | undefined
let currentEl: HTMLElement | null = null

const CARD_W = 480

const chatInput = useEditor({
  editable: !props.readOnly,
  extensions: [
    StarterKit.configure({ heading: false, horizontalRule: false }),
    Mathematics,
    Placeholder.configure({ placeholder: 'Ask or reply…' }),
  ],
  editorProps: {
    handleKeyDown: (_view, event) => {
      if (event.key === 'Enter' && !event.shiftKey) {
        event.preventDefault()
        void submit()
        return true
      }
      if (event.key === 'Escape') {
        event.preventDefault()
        close()
        return true
      }
      return false
    },
  },
  onFocus: () => {
    inputFocused.value = true
    pinned.value = true
    clearHide()
  },
  onBlur: () => {
    inputFocused.value = false
  },
  onUpdate: ({ editor }) => {
    hasInput.value = editor.getText().trim().length > 0
  },
})

const whisper = computed(() => {
  threadVersion.value
  if (!active.value || active.value.kind !== 'margin') return null
  return listWhispers(props.editor).find((w) => w.id === active.value!.id) ?? null
})

const markerTitle = computed(() => {
  threadVersion.value
  if (!active.value || active.value.kind !== 'marker') return ''
  let found = ''
  props.editor.state.doc.descendants((node) => {
    if (node.type.name === 'aiMarker' && node.attrs.id === active.value!.id) {
      found = String(node.attrs.title ?? '')
      return false
    }
  })
  return found
})

const thread = computed(() => {
  threadVersion.value
  if (!active.value) return null
  const legacy = whisper.value ? { note: whisper.value.note, agent: whisper.value.agent } : undefined
  return getThread(props.ydoc, active.value.id, legacy)
})

const isPending = computed(() => (active.value ? pendingChats.has(active.value.id) : false))
const errorMsg = computed(() => (active.value ? failedChats.get(active.value.id) : undefined))

function clearHide() {
  clearTimeout(hideTimer)
  hideTimer = undefined
}

function scheduleHide() {
  clearHide()
  if (inputFocused.value || pinned.value || isPending.value) return
  hideTimer = setTimeout(() => {
    if (!inputFocused.value && !pinned.value && !isPending.value) close()
  }, 220)
}

function close() {
  clearHide()
  currentEl = null
  active.value = null
  inputFocused.value = false
  pinned.value = false
}

function positionCard(el: HTMLElement) {
  const box = props.column.getBoundingClientRect()
  const r = el.getBoundingClientRect()
  const cardW = Math.min(CARD_W, box.width)
  const maxLeft = Math.max(0, box.width - cardW)
  left.value = Math.max(0, Math.min(r.left - box.left, maxLeft))
  top.value = r.bottom - box.top + 8
}

function openAnchor(el: HTMLElement, id: string, kind: 'margin' | 'marker', focusInput = false) {
  clearHide()
  currentEl = el
  positionCard(el)
  active.value = { id, kind, el }
  pinned.value = focusInput
  const existing = getThread(props.ydoc, id)
  viewMode.value = !focusInput && existing.summary ? 'summary' : 'chat'
  if (focusInput && !props.readOnly) {
    nextTick(() => chatInput.value?.commands.focus('end'))
  }
}

function onMouseOver(e: MouseEvent) {
  const target = (e.target as HTMLElement | null)?.closest('[data-whisper-id], [data-ai-marker-id]') as HTMLElement | null
  if (!target) return
  const whisperId = target.getAttribute('data-whisper-id')
  const markerId = target.getAttribute('data-ai-marker-id')
  const id = whisperId || markerId
  if (!id) return
  const kind: 'margin' | 'marker' = whisperId ? 'margin' : 'marker'
  if (currentEl === target && active.value?.id === id) {
    clearHide()
    return
  }
  if (pinned.value && active.value) return
  openAnchor(target, id, kind, false)
}

function onMouseOut(e: MouseEvent) {
  const target = (e.target as HTMLElement | null)?.closest('[data-whisper-id], [data-ai-marker-id]') as HTMLElement | null
  if (!target || target !== currentEl) return
  if ((e.relatedTarget as HTMLElement | null)?.closest('[data-ai-chat-card]')) return
  scheduleHide()
}

function onClickAnchor(e: MouseEvent) {
  const target = (e.target as HTMLElement | null)?.closest('[data-whisper-id], [data-ai-marker-id]') as HTMLElement | null
  if (!target) return
  const whisperId = target.getAttribute('data-whisper-id')
  const markerId = target.getAttribute('data-ai-marker-id')
  const id = whisperId || markerId
  if (!id) return
  const kind: 'margin' | 'marker' = whisperId ? 'margin' : 'marker'
  openAnchor(target, id, kind, false)
  pinned.value = true
}

function onDocumentMouseDown(e: MouseEvent) {
  if (!active.value) return
  const el = e.target as HTMLElement | null
  if (el?.closest('[data-ai-chat-card], [data-whisper-id], [data-ai-marker-id]')) return
  close()
}

function contextFor(anchor: Anchor): { selectedText?: string; context?: string } {
  if (anchor.kind === 'margin') {
    const w = whisper.value
    if (!w) return {}
    return {
      selectedText: w.text,
      context: props.editor.state.doc.resolve(w.from).parent.textContent,
    }
  }
  let ctx = ''
  props.editor.state.doc.descendants((node, pos) => {
    if (node.type.name === 'aiMarker' && node.attrs.id === anchor.id) {
      ctx = props.editor.state.doc.resolve(pos).parent.textContent
      return false
    }
  })
  return { context: ctx }
}

async function submit() {
  if (props.readOnly || !active.value || !chatInput.value || isPending.value) return
  const text = chatInput.value.getText({ blockSeparator: '\n' }).trim()
  if (!text) return
  const anchor = active.value
  const ctx = contextFor(anchor)
  chatInput.value.commands.clearContent()
  hasInput.value = false
  pinned.value = true
  await sendChatMessage({
    editor: props.editor,
    ydoc: props.ydoc,
    id: anchor.id,
    kind: anchor.kind,
    userText: text,
    selectedText: ctx.selectedText,
    context: ctx.context,
    onMarginReply:
      anchor.kind === 'margin' && !whisper.value?.note
        ? (note, agent) => setWhisper(props.editor, anchor.id, { note, agent }, false, props.ydoc)
        : undefined,
  })
}

async function summarize() {
  if (props.readOnly || !active.value || isPending.value) return
  pinned.value = true
  const ctx = contextFor(active.value)
  const ok = await summarizeThread({
    editor: props.editor,
    ydoc: props.ydoc,
    id: active.value.id,
    kind: active.value.kind,
    selectedText: ctx.selectedText,
    context: ctx.context,
  })
  if (ok) viewMode.value = 'summary'
}

function switchToChat() {
  viewMode.value = 'chat'
  pinned.value = true
  if (!props.readOnly) {
    nextTick(() => chatInput.value?.commands.focus('end'))
  }
}

async function retry() {
  if (!active.value) return
  if (active.value.kind === 'margin' && (!thread.value || thread.value.messages.length === 0)) {
    await fetchNote(props.editor, active.value.id, props.ydoc)
    return
  }
  const ctx = contextFor(active.value)
  await sendChatMessage({
    editor: props.editor,
    ydoc: props.ydoc,
    id: active.value.id,
    kind: active.value.kind,
    selectedText: ctx.selectedText,
    context: ctx.context,
  })
}

function insertRichContent(contentMd: string, agent?: string) {
  if (props.readOnly || !active.value) return
  if (active.value.kind === 'margin') {
    promoteWhisper(props.editor, active.value.id, contentMd, agent, props.ydoc)
    close()
    return
  }
  let after = -1
  props.editor.state.doc.descendants((node, pos) => {
    if (node.type.name === 'aiMarker' && node.attrs.id === active.value!.id) {
      after = props.editor.state.doc.resolve(pos + node.nodeSize).after(1)
      return false
    }
  })
  if (after >= 0) {
    props.editor
      .chain()
      .focus()
      .insertContentAt(after, {
        type: 'aiSource',
        attrs: { agent: agent ?? 'ai', provenance: 'ai_agent' },
        content: markdownToAiSourceContent(props.editor, contentMd),
      })
      .run()
  }
}

function dismissAnchor() {
  if (!active.value || props.readOnly) return
  if (active.value.kind === 'margin') {
    setWhisper(props.editor, active.value.id, null, true, props.ydoc)
  } else {
    removeMarker(props.editor, props.ydoc, active.value.id)
  }
  close()
}

watch(openChatRequest, (req) => {
  if (!req) return
  const attr = req.kind === 'margin' ? 'data-whisper-id' : 'data-ai-marker-id'
  const el = props.editor.view.dom.querySelector(`[${attr}="${req.id}"]`) as HTMLElement | null
  if (el) openAnchor(el, req.id, req.kind, req.focusInput)
})

watch(
  () => [thread.value?.messages.length, isPending.value, viewMode.value],
  () => {
    if (viewMode.value !== 'chat') return
    nextTick(() => {
      if (scrollBox.value) scrollBox.value.scrollTop = scrollBox.value.scrollHeight
    })
  },
)

const onMapChange = () => {
  threadVersion.value++
}
const onEditorUpdate = () => {
  threadVersion.value++
}

onMounted(() => {
  const dom = props.editor.view.dom
  dom.addEventListener('mouseover', onMouseOver)
  dom.addEventListener('mouseout', onMouseOut)
  dom.addEventListener('click', onClickAnchor)
  document.addEventListener('mousedown', onDocumentMouseDown)
  props.editor.on('update', onEditorUpdate)
  if (props.ydoc) aiChatsOf(props.ydoc).observe(onMapChange)
})

onBeforeUnmount(() => {
  clearHide()
  const dom = props.editor.view.dom
  dom.removeEventListener('mouseover', onMouseOver)
  dom.removeEventListener('mouseout', onMouseOut)
  dom.removeEventListener('click', onClickAnchor)
  document.removeEventListener('mousedown', onDocumentMouseDown)
  props.editor.off('update', onEditorUpdate)
  if (props.ydoc) aiChatsOf(props.ydoc).unobserve(onMapChange)
})
</script>

<template>
  <div
    v-if="active"
    data-ai-chat-card
    role="dialog"
    aria-label="AI chat"
    class="absolute z-40 flex w-[min(30rem,100%)] flex-col overflow-hidden rounded-lg border bg-popover text-popover-foreground shadow-lg"
    :style="{ top: `${top}px`, left: `${left}px` }"
    @mouseenter="clearHide"
    @mouseleave="scheduleHide"
  >
    <div class="flex items-center justify-between gap-2 border-b px-3 py-2">
      <div class="flex min-w-0 items-center gap-1.5 text-xs">
        <Sparkles class="size-3.5 shrink-0 text-ai-500" />
        <span v-if="viewMode === 'summary' && thread?.summary" class="truncate font-medium text-foreground">
          {{ thread.summary.title }}
        </span>
        <span v-else-if="active.kind === 'margin'" class="truncate text-muted-foreground">
          on “<span class="font-medium text-foreground">{{ whisper?.text }}</span>”
        </span>
        <span v-else class="truncate font-medium text-foreground">
          {{ thread?.title || markerTitle || 'AI Chat' }}
        </span>
      </div>
      <div class="flex shrink-0 items-center gap-1">
        <Button
          v-if="viewMode === 'chat' && thread?.messages.length && !readOnly"
          variant="ghost"
          size="xs"
          aria-label="Summarize"
          title="Summarize conversation into an info card"
          :disabled="isPending"
          class="h-6 gap-1 px-1.5 text-[11px] text-ai-600 hover:bg-ai-50 hover:text-ai-700 dark:text-ai-300 dark:hover:bg-ai-700/25"
          @click="summarize"
        >
          <FileText class="size-3" />
          <span>Summarize</span>
        </Button>
        <Button
          v-if="viewMode === 'summary'"
          variant="ghost"
          size="xs"
          aria-label="Continue chat"
          title="Switch to full conversation"
          class="h-6 gap-1 px-1.5 text-[11px] text-muted-foreground hover:text-foreground"
          @click="switchToChat"
        >
          <MessageSquare class="size-3" />
          <span>Chat</span>
        </Button>
        <Button
          v-if="!readOnly"
          variant="ghost"
          size="icon-xs"
          aria-label="Dismiss"
          title="Remove"
          class="text-muted-foreground hover:text-destructive"
          @click="dismissAnchor"
        >
          <Trash2 class="size-3.5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="Close"
          title="Close (Esc)"
          class="text-muted-foreground hover:text-foreground"
          @click="close"
        >
          <X class="size-3.5" />
        </Button>
      </div>
    </div>

    <template v-if="viewMode === 'summary' && thread?.summary">
      <div class="max-h-[24rem] space-y-2.5 overflow-y-auto px-3.5 py-3">
        <div class="flex items-center justify-between gap-2">
          <span class="rounded-full bg-ai-50 px-2 py-0.5 text-[10px] font-medium tracking-wide text-ai-700 dark:bg-ai-700/30 dark:text-ai-300">
            Summary
          </span>
          <span v-if="thread.summary.agent" class="text-[11px] text-muted-foreground">
            {{ thread.summary.agent }}
          </span>
        </div>
        <AiRichMessage :markdown="thread.summary.bodyMd" />
      </div>
      <div v-if="!readOnly" class="flex items-center justify-between gap-2 border-t bg-background/60 px-3 py-2">
        <div class="flex items-center gap-1">
          <Button
            variant="ghost"
            size="xs"
            class="h-6 gap-1 px-2 text-[11px] text-muted-foreground hover:text-foreground"
            @click="insertRichContent(thread.summary.bodyMd, thread.summary.agent)"
          >
            <CornerDownLeft class="size-3" />
            <span>Insert below</span>
          </Button>
          <Button
            variant="ghost"
            size="xs"
            :disabled="isPending"
            class="h-6 gap-1 px-2 text-[11px] text-muted-foreground hover:text-foreground"
            @click="summarize"
          >
            <RotateCcw class="size-3" />
            <span>Refresh</span>
          </Button>
        </div>
        <Button
          variant="ghost"
          size="xs"
          class="h-6 gap-1 px-2 text-[11px] text-ai-600 hover:bg-ai-50 hover:text-ai-700 dark:text-ai-300 dark:hover:bg-ai-700/25"
          @click="switchToChat"
        >
          <MessageSquare class="size-3" />
          <span>Continue chat</span>
        </Button>
      </div>
    </template>

    <template v-else>
      <div ref="scrollBox" class="max-h-[24rem] space-y-3 overflow-y-auto px-3.5 py-3">
        <p v-if="!thread?.messages.length && !isPending && !errorMsg" class="text-xs text-muted-foreground">
          Ask a question or start collaborating on this point in your note.
        </p>

        <Message v-for="m in thread?.messages" :key="m.id" :from="m.role">
          <MessageContent>
            <AiRichMessage :markdown="m.contentMd" />
          </MessageContent>
          <MessageActions v-if="m.role === 'assistant' && !readOnly">
            <MessageAction label="Insert below" tooltip="Insert into note" @click="insertRichContent(m.contentMd, m.agent)">
              <CornerDownLeft class="size-3" />
              <span>Insert below</span>
            </MessageAction>
          </MessageActions>
        </Message>

        <div v-if="isPending" class="flex items-center gap-2 text-xs text-muted-foreground">
          <span class="size-1.5 animate-pulse rounded-full bg-ai-500" />
          <span>Thinking…</span>
        </div>

        <div
          v-if="errorMsg"
          role="alert"
          class="flex items-center justify-between gap-2 rounded-md border border-amber-500/30 bg-amber-500/10 px-2.5 py-1.5 text-xs text-amber-700 dark:text-amber-300"
        >
          <span class="min-w-0 break-words">{{ errorMsg }}</span>
          <button
            type="button"
            class="inline-flex shrink-0 items-center gap-1 font-medium underline hover:opacity-80"
            @click="retry"
          >
            <RotateCcw class="size-3" />
            Retry
          </button>
        </div>
      </div>

      <div v-if="!readOnly" class="border-t bg-background/60 p-2">
        <div class="flex items-end gap-1.5 rounded-md border bg-background px-2.5 py-1.5 focus-within:ring-2 focus-within:ring-ring/40">
          <EditorContent
            v-if="chatInput"
            :editor="chatInput"
            class="ai-chat-input max-h-24 min-w-0 flex-1 overflow-y-auto text-xs leading-relaxed"
          />
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label="Send message"
            title="Send (Enter)"
            :disabled="isPending || !hasInput"
            class="shrink-0 text-ai-500 hover:bg-ai-50 hover:text-ai-700 disabled:opacity-40 dark:hover:bg-ai-700/25"
            @click="submit"
          >
            <ArrowUp class="size-3.5" />
          </Button>
        </div>
      </div>
    </template>
  </div>
</template>
