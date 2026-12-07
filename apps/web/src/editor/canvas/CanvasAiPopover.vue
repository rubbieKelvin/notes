<script setup lang="ts">
import { ArrowUp, RotateCcw, Sparkles, Undo2, WandSparkles, X } from '@lucide/vue'
import { Mathematics } from '@tiptap/extension-mathematics'
import { Placeholder } from '@tiptap/extensions'
import { StarterKit } from '@tiptap/starter-kit'
import { EditorContent, useEditor } from '@tiptap/vue-3'
import { nextTick, ref, watch } from 'vue'
import { Message, MessageContent } from '@/components/ai-elements/message'
import { Button } from '@/components/ui/button'
import { api, errorText } from '../../api'
import AiRichMessage from '../AiRichMessage.vue'
import type Canvas from './Canvas.vue'
import { applyCanvasOps, serializeScene, type CanvasOp } from './canvasAi'
import { contains } from './geometry'

type CanvasMsg = {
  id: string
  role: 'user' | 'assistant'
  contentMd: string
  applied?: number
}

const props = defineProps<{
  canvas?: InstanceType<typeof Canvas>
  selectionCount: number
  open: boolean
}>()

const emit = defineEmits<{ close: [] }>()

const messages = ref<CanvasMsg[]>([])
const busy = ref(false)
const error = ref('')
const hasInput = ref(false)
const scrollBox = ref<HTMLElement | null>(null)

const chatInput = useEditor({
  extensions: [
    StarterKit.configure({ heading: false, horizontalRule: false }),
    Mathematics,
    Placeholder.configure({ placeholder: 'Describe what to draw, sketch, or edit…' }),
  ],
  editorProps: {
    handleKeyDown: (_view, event) => {
      if (event.key === 'Enter' && !event.shiftKey) {
        event.preventDefault()
        void send()
        return true
      }
      if (event.key === 'Escape') {
        event.preventDefault()
        emit('close')
        return true
      }
      return false
    },
  },
  onUpdate: ({ editor }) => {
    hasInput.value = editor.getText().trim().length > 0
  },
})

const suggestions = () =>
  props.selectionCount > 0
    ? ['Turn selection into a clean diagram', 'Add the next step', 'Align & label these shapes']
    : ['Draw a 3-step flowchart', 'Sketch a sine wave', 'Create a 2x2 priority matrix']

async function send(presetText?: string) {
  const c = props.canvas
  if (!c || busy.value) return
  const text = (presetText ?? chatInput.value?.getText({ blockSeparator: '\n' }) ?? '').trim()
  if (!text) return

  if (!presetText) {
    chatInput.value?.commands.clearContent()
    hasInput.value = false
  }
  messages.value.push({ id: crypto.randomUUID(), role: 'user', contentMd: text })
  busy.value = true
  error.value = ''

  try {
    const selectedIds = new Set(c.selectedShapes().map((s) => s.id))
    const viewport = c.viewport
    const scene = serializeScene(c.store.shapes.value, selectedIds, viewport)
    const res = await api<{ reply: string; ops: CanvasOp[]; agent_id: string }>('/v1/canvas/ai', {
      body: {
        messages: messages.value.map((m) => ({ role: m.role, content: m.contentMd })),
        scene,
        viewport,
        selection_ids: [...selectedIds],
      },
    })
    const { applied, bounds } = applyCanvasOps(c.store, res.ops ?? [], viewport)
    if (bounds && !contains(viewport, bounds)) {
      c.zoomToBounds(bounds)
    }
    messages.value.push({
      id: crypto.randomUUID(),
      role: 'assistant',
      contentMd: res.reply,
      applied,
    })
  } catch (e) {
    error.value = errorText(e)
  } finally {
    busy.value = false
    nextTick(() => {
      if (scrollBox.value) scrollBox.value.scrollTop = scrollBox.value.scrollHeight
    })
  }
}

function undoLast() {
  props.canvas?.store.undo.undo()
}

function clearChat() {
  messages.value = []
  error.value = ''
}

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) nextTick(() => chatInput.value?.commands.focus('end'))
  },
)
</script>

<template>
  <div
    v-if="open"
    role="dialog"
    aria-label="AI Canvas"
    class="absolute right-3 bottom-3 z-[1001] flex w-[26rem] max-w-[calc(100%-1.5rem)] flex-col overflow-hidden rounded-lg border bg-popover text-popover-foreground shadow-lg"
    @pointerdown.stop
    @keydown.stop
  >
    <div class="flex items-center justify-between gap-2 border-b px-3 py-2">
      <div class="flex min-w-0 items-center gap-1.5 text-xs">
        <WandSparkles class="size-3.5 shrink-0 text-ai-500" />
        <span class="font-medium">AI Canvas</span>
        <span class="rounded-full bg-muted px-1.5 py-0.5 text-[10px] text-muted-foreground">
          {{ selectionCount ? `${selectionCount} selected` : 'Viewport' }}
        </span>
      </div>
      <div class="flex items-center gap-0.5">
        <Button
          v-if="messages.length"
          variant="ghost"
          size="icon-xs"
          aria-label="Clear chat"
          title="New chat"
          class="text-muted-foreground hover:text-foreground"
          @click="clearChat"
        >
          <RotateCcw class="size-3.5" />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="Close AI Canvas"
          title="Close (Esc)"
          class="text-muted-foreground hover:text-foreground"
          @click="emit('close')"
        >
          <X class="size-3.5" />
        </Button>
      </div>
    </div>

    <div ref="scrollBox" class="max-h-72 space-y-2.5 overflow-y-auto px-3 py-2.5">
      <div v-if="!messages.length && !busy" class="space-y-2">
        <p class="text-xs text-muted-foreground">
          Ask AI to draw diagrams, sketch curves, add equations, or reorganize shapes (no vision required).
        </p>
        <div class="flex flex-wrap gap-1.5">
          <button
            v-for="s in suggestions()"
            :key="s"
            type="button"
            class="inline-flex items-center gap-1 rounded-full border bg-background px-2.5 py-1 text-[11px] text-muted-foreground transition-colors hover:border-ai-300 hover:text-foreground"
            @click="send(s)"
          >
            <Sparkles class="size-2.5 text-ai-500" />
            <span>{{ s }}</span>
          </button>
        </div>
      </div>

      <Message v-for="m in messages" :key="m.id" :from="m.role">
        <MessageContent>
          <AiRichMessage :markdown="m.contentMd" />
        </MessageContent>
        <div v-if="m.role === 'assistant' && m.applied" class="flex items-center gap-2 text-[11px] text-muted-foreground">
          <span class="rounded-full bg-ai-50 px-2 py-0.5 text-[10px] font-medium text-ai-700 dark:bg-ai-700/30 dark:text-ai-300">
            Applied {{ m.applied }} {{ m.applied === 1 ? 'change' : 'changes' }}
          </span>
          <button
            type="button"
            class="inline-flex items-center gap-1 hover:text-foreground"
            @click="undoLast"
          >
            <Undo2 class="size-3" />
            <span>Undo</span>
          </button>
        </div>
      </Message>

      <div v-if="busy" class="flex items-center gap-2 text-xs text-muted-foreground">
        <span class="size-1.5 animate-pulse rounded-full bg-ai-500" />
        <span>Drawing…</span>
      </div>

      <p
        v-if="error"
        role="alert"
        class="rounded-md border border-amber-500/30 bg-amber-500/10 px-2.5 py-1.5 text-xs text-amber-700 dark:text-amber-300"
      >
        {{ error }}
      </p>
    </div>

    <div class="border-t bg-background/60 p-2">
      <div class="flex items-end gap-1.5 rounded-md border bg-background px-2.5 py-1.5 focus-within:ring-2 focus-within:ring-ring/40">
        <EditorContent
          v-if="chatInput"
          :editor="chatInput"
          class="ai-chat-input max-h-20 min-w-0 flex-1 overflow-y-auto text-xs leading-relaxed"
        />
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="Send to canvas AI"
          title="Send (Enter)"
          :disabled="busy || !hasInput"
          class="shrink-0 text-ai-500 hover:bg-ai-50 hover:text-ai-700 disabled:opacity-40 dark:hover:bg-ai-700/25"
          @click="send()"
        >
          <ArrowUp class="size-3.5" />
        </Button>
      </div>
    </div>
  </div>
</template>
