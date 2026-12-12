<script setup lang="ts">
import { Editor, EditorContent } from '@tiptap/vue-3'
import { computed, onBeforeUnmount, ref, shallowRef } from 'vue'
import { WebsocketProvider } from 'y-websocket'
import * as Y from 'yjs'
import { displayName, type Me } from './api'
import { canvasesOf } from './editor/canvas/store'
import { noteExtensions } from './editor/extensions'
import AiChatHoverCard from './editor/AiChatHoverCard.vue'
import LinkHoverCard from './editor/LinkHoverCard.vue'
import TableOfContents from './editor/TableOfContents.vue'
import NoteSkeleton from './NoteSkeleton.vue'

const props = defineProps<{
  me: Me
  docId: string
  pageTitle: string
  readOnly: boolean
}>()

const emit = defineEmits<{
  status: [label: string, cls: string]
}>()

const ydoc = new Y.Doc()
canvasesOf(ydoc)
const wsBase = `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/v1/sync`
const provider = new WebsocketProvider(wsBase, props.docId, ydoc)

const hue = [...props.me.email].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 0)
provider.awareness.setLocalStateField('user', { name: displayName(props.me), color: `hsl(${hue} 70% 45%)` })

const status = ref<'connecting' | 'connected' | 'disconnected'>('connecting')
const synced = ref(provider.synced)
const initialSynced = ref(provider.synced)
const saving = ref(false)
let saveTimer: ReturnType<typeof setTimeout> | undefined

function emitSync() {
  if (status.value === 'disconnected') emit('status', 'Offline', 'bg-amber-50 text-amber-700 dark:bg-amber-950/60 dark:text-amber-300')
  else if (status.value === 'connecting' || !synced.value) emit('status', 'Syncing…', 'bg-muted text-muted-foreground')
  else if (saving.value) emit('status', 'Saving…', 'bg-muted text-muted-foreground')
  else emit('status', 'Saved', 'bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300')
}

provider.on('status', (e: { status: 'connecting' | 'connected' | 'disconnected' }) => {
  status.value = e.status
  if (e.status !== 'connected') synced.value = false
  emitSync()
})
provider.on('sync', (isSynced: boolean) => {
  synced.value = isSynced
  if (isSynced) initialSynced.value = true
  emitSync()
})
ydoc.on('update', (_u: Uint8Array, origin: unknown) => {
  if (props.readOnly || origin === provider) return
  if (status.value === 'connected' && synced.value) {
    saving.value = true
    emitSync()
    clearTimeout(saveTimer)
    saveTimer = setTimeout(() => {
      saving.value = false
      emitSync()
    }, 450)
  }
})

const editor = shallowRef<Editor>()
editor.value = new Editor({
  editable: !props.readOnly,
  editorProps: { attributes: { class: 'prose prose-stone dark:prose-invert max-w-none focus:outline-none' } },
  extensions: noteExtensions({
    ydoc,
    provider,
    docId: props.docId,
    readOnly: props.readOnly,
    field: 'default',
    editor: () => editor.value,
  }),
})

const column = ref<HTMLElement>()
const ready = computed(() => initialSynced.value && !!editor.value)

onBeforeUnmount(() => {
  clearTimeout(saveTimer)
  editor.value?.destroy()
  provider.destroy()
  ydoc.destroy()
})
</script>

<template>
  <div class="flex min-w-0 flex-1 justify-center">
    <div ref="column" class="relative w-full max-w-3xl px-4 py-6 sm:px-8 sm:py-10">
      <h1 class="mb-6 text-2xl font-bold tracking-tight sm:text-3xl">{{ pageTitle }}</h1>
      <NoteSkeleton v-if="!ready" />
      <EditorContent v-else-if="editor" :editor="editor" />
      <LinkHoverCard v-if="editor && column && ready" :editor="editor" :column="column" :read-only="readOnly" />
      <AiChatHoverCard v-if="editor && column && ready" :editor="editor" :column="column" :ydoc="ydoc" :read-only="readOnly" />
    </div>
    <aside class="hidden w-56 shrink-0 py-10 pr-6 xl:block">
      <div class="sticky top-20">
        <TableOfContents v-if="editor && ready" :editor="editor" />
      </div>
    </aside>
  </div>
</template>
