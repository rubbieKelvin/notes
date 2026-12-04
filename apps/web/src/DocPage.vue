<script setup lang="ts">
import { Baseline, Bold, Check, ChevronDown, Code, Download, FileCode, FileText, Italic, Link2, Pencil, Search, Sparkles, Strikethrough, Trash2, X } from '@lucide/vue'
import { EditorContent } from '@tiptap/vue-3'
import { BubbleMenu } from '@tiptap/vue-3/menus'
import { TextSelection } from '@tiptap/pm/state'
import { computed, nextTick, onBeforeUnmount, ref, watch, watchEffect } from 'vue'
import { WebsocketProvider } from 'y-websocket'
import * as Y from 'yjs'
import { api, displayName, errorText, type DocInfo, type Me } from './api'
import NoteDetailsDialog from './NoteDetailsDialog.vue'
import NoteSwitcher from './NoteSwitcher.vue'
import UserMenu from './UserMenu.vue'
import InboxPill from './InboxPill.vue'
import McpPill from './McpPill.vue'
import { requestWhisper } from './editor/AiMargin'
import { noteExtensions } from './editor/extensions'
import { useTabEditor, useTabs } from './editor/tabs'
import NoteTabs from './NoteTabs.vue'
import NoteSkeleton from './NoteSkeleton.vue'
import TagsPopover from './TagsPopover.vue'
import { canvasesOf } from './editor/canvas/store'
import MarginWhispers from './editor/MarginWhispers.vue'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { Separator } from '@/components/ui/separator'
import { EDITOR_FONTS, NOTE_COLORS, type EditorFontId, type NoteColorId } from './editor/TextStyleMarks'
import BlockToolbar from './editor/BlockToolbar.vue'
import FindReplaceBar from './editor/FindReplaceBar.vue'
import LinkHoverCard from './editor/LinkHoverCard.vue'
import MathPopover from './editor/MathPopover.vue'
import { confirmDialog, promptDialog, toast } from './ui/feedback'
import ShareDialog from './ShareDialog.vue'
import CommentsPanel from './CommentsPanel.vue'
import { sheetReady } from './telemetry'

const props = defineProps<{ me: Me; doc: DocInfo; docs: DocInfo[] }>()
const owner = props.doc.role === 'owner'
const readOnly = props.doc.role === 'view'

// The yrs server owns the document; every tab of it stays in sync over this socket.
const ydoc = new Y.Doc()
canvasesOf(ydoc) // define root types before the first update arrives; defining one mid-sync breaks re-encoding that update
const wsBase = `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/v1/sync`
const provider = new WebsocketProvider(wsBase, props.doc.id, ydoc)
const status = ref<'connecting' | 'connected' | 'disconnected'>('connecting')
const synced = ref(provider.synced)
const initialSynced = ref(provider.synced)
const saving = ref(false)
const pendingOffline = ref(false)
let saveTimer: ReturnType<typeof setTimeout> | undefined

// Shown to others on shared canvases (cursor label and color).
const hue = [...props.me.email].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 0)
provider.awareness.setLocalStateField('user', { name: displayName(props.me), color: `hsl(${hue} 70% 45%)` })
provider.on('status', (e: { status: 'connecting' | 'connected' | 'disconnected' }) => {
  status.value = e.status
  if (e.status !== 'connected') synced.value = false
})
provider.on('sync', (isSynced: boolean) => {
  synced.value = isSynced
  if (isSynced) {
    initialSynced.value = true
    pendingOffline.value = false
  }
})
if (!readOnly) provider.once('sync', () => sheetReady(props.doc.id))

const onDocUpdate = (_update: Uint8Array, origin: unknown) => {
  if (readOnly || origin === provider) return
  if (status.value === 'connected' && synced.value) {
    saving.value = true
    clearTimeout(saveTimer)
    saveTimer = setTimeout(() => { saving.value = false }, 450)
  } else {
    pendingOffline.value = true
  }
}
ydoc.on('update', onDocUpdate)

const syncBadge = computed(() => {
  if (status.value === 'disconnected') {
    return {
      label: pendingOffline.value ? 'Offline · Unsaved' : 'Offline',
      cls: 'bg-amber-50 text-amber-700 dark:bg-amber-950/60 dark:text-amber-300',
      title: 'Edits are kept locally and sync when the connection returns (⌘S to retry)',
    }
  }
  if (status.value === 'connecting' || !synced.value) {
    return { label: 'Syncing…', cls: 'bg-muted text-muted-foreground', title: 'Syncing with server…' }
  }
  if (saving.value) {
    return { label: 'Saving…', cls: 'bg-muted text-muted-foreground', title: 'Saving changes…' }
  }
  return { label: 'Saved', cls: 'text-muted-foreground', title: 'All changes synced (⌘S to force save)' }
})

function forceSave() {
  if (readOnly) return
  if (status.value === 'disconnected') {
    provider.connect()
    return
  }
  saving.value = true
  clearTimeout(saveTimer)
  const check = () => {
    const ws = provider.ws
    if (status.value === 'connected' && ws && ws.readyState === WebSocket.OPEN && ws.bufferedAmount > 0) {
      saveTimer = setTimeout(check, 50)
      return
    }
    saveTimer = setTimeout(() => {
      saving.value = false
      if (status.value === 'connected' && synced.value) pendingOffline.value = false
    }, 250)
  }
  check()
}

const meta = ydoc.getMap<string>('meta')
// Until the Y.Doc syncs, show the title the server already gave us.
const title = ref(meta.get('title') ?? props.doc.title)
meta.observe(() => (title.value = meta.get('title') ?? ''))
const details = ref<InstanceType<typeof NoteDetailsDialog>>()

async function deletePage() {
  if (!(await confirmDialog({ title: `Delete “${title.value || 'Untitled'}”?`, body: "The page, its canvases and margin notes are deleted for good. This can't be undone.", confirmLabel: 'Delete page', danger: true }))) return
  try {
    await api(`/v1/docs/${props.doc.id}`, { method: 'DELETE' })
    location.assign('/')
  } catch (e) {
    toast(errorText(e), 'error')
  }
}
watchEffect(() => (document.title = `${title.value || 'Untitled'} · opennotes`))

const column = ref<HTMLElement>()
const findBar = ref<InstanceType<typeof FindReplaceBar>>()

function onGlobalKey(e: KeyboardEvent) {
  if (!(e.metaKey || e.ctrlKey) || e.shiftKey) return
  const key = e.key.toLowerCase()
  if (key === 'f' && !e.altKey) {
    e.preventDefault()
    findBar.value?.open()
  } else if ((key === 'h' && !e.altKey) || (key === 'f' && e.altKey)) {
    e.preventDefault()
    findBar.value?.open({ replace: !readOnly })
  } else if (key === 's' && !e.altKey) {
    e.preventDefault()
    forceSave()
  }
}
window.addEventListener('keydown', onGlobalKey)

const { tabs, active: activeTab } = useTabs(ydoc)
const editor = useTabEditor(activeTab, (field, switched) => ({
  autofocus: readOnly || !initialSynced.value ? false : (switched ? 'start' : 'end'),
  editable: initialSynced.value && !readOnly,
  editorProps: { attributes: { class: 'prose prose-stone dark:prose-invert max-w-none' } },
  extensions: noteExtensions({
    ydoc, provider, docId: props.doc.id, readOnly, me: props.me, field, editor: () => editor.value,
    notes: () => props.docs.filter((d) => d.id !== props.doc.id),
  }),
}))
const sharedBy = computed(() => (owner ? '' : `${props.doc.owner_name} shared this · ${readOnly ? 'Can view' : 'Can edit'}`))

watch(initialSynced, (ready) => {
  if (!ready || !editor.value) return
  editor.value.setEditable(!readOnly)
  if (!readOnly) nextTick(() => editor.value?.commands.focus('end'))
})

onBeforeUnmount(() => {
  clearTimeout(saveTimer)
  ydoc.off('update', onDocUpdate)
  window.removeEventListener('keydown', onGlobalKey)
  provider.destroy()
  ydoc.destroy()
})

const colorMenuOpen = ref(false)
const fontMenuOpen = ref(false)

// Formatting is for selected text: not for a selected file, canvas or equation.
const onlyText = ({ view, state, from, to }: { view: { hasFocus: () => boolean }; state: { selection: unknown; doc: { textBetween: (a: number, b: number) => string } }; from: number; to: number }) =>
  (view.hasFocus() || colorMenuOpen.value || fontMenuOpen.value) && state.selection instanceof TextSelection && state.doc.textBetween(from, to).trim().length > 0

const activeTextColor = computed(() => (editor.value?.getAttributes('textColor').color as NoteColorId | undefined) ?? null)
const activeHighlight = computed(() => (editor.value?.getAttributes('textHighlight').color as NoteColorId | undefined) ?? null)
const activeFont = computed(() => (editor.value?.getAttributes('fontFamily').font as EditorFontId | undefined) ?? 'sans')
const activeFontLabel = computed(() => EDITOR_FONTS.find((f) => f.id === activeFont.value)?.label ?? 'Default')

function setTextColor(color: NoteColorId | null) {
  const e = editor.value
  if (!e) return
  const chain = e.chain().focus()
  if (!color || activeTextColor.value === color) chain.unsetTextColor().run()
  else chain.setTextColor(color).run()
  colorMenuOpen.value = false
}

function setHighlight(color: NoteColorId | null) {
  const e = editor.value
  if (!e) return
  const chain = e.chain().focus()
  if (!color || activeHighlight.value === color) chain.unsetTextHighlight().run()
  else chain.setTextHighlight(color).run()
  colorMenuOpen.value = false
}

function setFont(font: EditorFontId) {
  const e = editor.value
  if (!e) return
  e.chain().focus().setFontFamily(font).run()
  fontMenuOpen.value = false
}

const marks = [
  { name: 'bold', icon: Bold, key: '⌘B' },
  { name: 'italic', icon: Italic, key: '⌘I' },
  { name: 'strike', icon: Strikethrough, key: '⌘⇧S' },
  { name: 'code', icon: Code, key: '⌘E' },
] as const

async function toggleLink() {
  const e = editor.value
  if (!e) return
  if (e.isActive('link')) return void e.chain().focus().unsetLink().run()
  const url = await promptDialog({
    title: 'Add link',
    label: 'URL',
    value: '',
    placeholder: 'https://…',
    confirmLabel: 'Link',
    validate: (v) => (/^https?:\/\/\S+$/i.test(v.trim()) ? null : 'Use an http(s) URL'),
  })
  if (url?.trim()) e.chain().focus().setLink({ href: url.trim() }).run()
  else e.commands.focus()
}
</script>

<template>
  <header class="pointer-events-none fixed inset-x-0 top-0 z-40 flex items-center justify-between gap-2 px-4 py-3 text-sm [&>*]:pointer-events-auto">
    <div class="flex shrink-0 items-center gap-0.5 rounded-full bg-background/85 p-0.5 text-sm backdrop-blur">
      <UserMenu :me="me" />
      <NoteSwitcher :doc="doc" :docs="docs" :title="title" />
      <Button v-if="!readOnly" variant="ghost" size="icon-sm" class="rounded-full text-muted-foreground" aria-label="Edit title and description" title="Edit title and description" @click="details?.show()"><Pencil /></Button>
      <span v-if="sharedBy" class="mx-1.5 rounded-full bg-muted px-2 py-0.5 text-[11px] text-muted-foreground" data-shared-badge>{{ sharedBy }}</span>
      <button
        v-if="!readOnly || status !== 'connected'"
        type="button"
        class="mr-1.5 rounded-full px-2 py-0.5 text-[11px] font-medium transition-colors"
        :class="syncBadge.cls"
        :title="syncBadge.title"
        data-sync-status
        @click="forceSave"
      >{{ syncBadge.label }}</button>
    </div>
    <div v-if="initialSynced && tabs.length > 1" class="flex min-w-0 justify-center">
      <NoteTabs v-model="activeTab" :ydoc="ydoc" :tabs="tabs" :read-only="readOnly" mode="topbar" />
    </div>
    <div class="flex shrink-0 items-center gap-2">
      <Button
        v-if="editor" variant="outline" size="icon-sm"
        class="rounded-full bg-background/85 text-muted-foreground backdrop-blur"
        aria-label="Find in note" title="Find in note (⌘F)" @click="findBar?.open()"
      ><Search /></Button>
      <DropdownMenu :modal="false">
        <DropdownMenuTrigger as-child>
          <Button
            variant="outline" size="icon-sm"
            class="rounded-full bg-background/85 text-muted-foreground backdrop-blur"
            aria-label="Export note" title="Export note"
          ><Download /></Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <DropdownMenuItem as-child>
            <a :href="`/v1/docs/${doc.id}/export?format=md`" download><FileCode />Export Markdown (.md)</a>
          </DropdownMenuItem>
          <DropdownMenuItem as-child>
            <a :href="`/v1/docs/${doc.id}/export?format=pdf`" download><FileText />Export PDF (.pdf)</a>
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <TagsPopover :doc="doc" :docs="docs" />
      <InboxPill v-if="editor && !readOnly" :key="activeTab" :editor="editor" />
      <CommentsPanel :doc-id="doc.id" />
      <template v-if="owner">
      <ShareDialog :doc="doc" :me="me" :title="title" />
      <McpPill :doc="doc" />
      <Button variant="outline" size="icon-sm" class="rounded-full bg-background/85 text-muted-foreground backdrop-blur hover:bg-destructive/10 hover:text-destructive" aria-label="Delete this page" title="Delete this page" @click="deletePage"><Trash2 /></Button>
      </template>
    </div>
    <NoteDetailsDialog ref="details" :meta="meta" />
  </header>

  <main class="mx-auto max-w-[44rem] px-6 pt-28">
    <div ref="column" class="group/note relative">
      <NoteTabs v-if="initialSynced" v-model="activeTab" :ydoc="ydoc" :tabs="tabs" :read-only="readOnly" mode="add-only" />
      <NoteSkeleton v-if="!initialSynced" :offline="status === 'disconnected'" @retry="provider.connect()" />
      <!-- one editor per tab: everything bound to it remounts with it -->
      <div v-show="initialSynced" :key="activeTab">
        <BubbleMenu v-if="editor && !readOnly" :editor="editor" :should-show="onlyText" class="flex items-center gap-0.5 rounded-md border bg-popover p-0.5">
          <Button
            v-for="m in marks" :key="m.name" variant="ghost" size="icon-sm" :aria-label="m.name" :title="`${m.name} (${m.key})`" :aria-pressed="editor.isActive(m.name)"
            :class="editor.isActive(m.name) && 'bg-accent'" @click="editor.chain().focus().toggleMark(m.name).run()"
          ><component :is="m.icon" /></Button>
          <Button variant="ghost" size="icon-sm" aria-label="link" title="Link" :aria-pressed="editor.isActive('link')" :class="editor.isActive('link') && 'bg-accent'" @click="toggleLink"><Link2 /></Button>
          <Popover v-model:open="colorMenuOpen">
            <PopoverTrigger as-child>
              <Button
                variant="ghost" size="xs" class="gap-1 px-1.5" aria-label="Text color and highlight" title="Text color & highlight"
                :class="(activeTextColor || activeHighlight) && 'bg-accent'"
              >
                <Baseline
                  class="size-3.5"
                  :style="{
                    color: activeTextColor ? `var(--note-text-${activeTextColor})` : undefined,
                    backgroundColor: activeHighlight ? `var(--note-hl-${activeHighlight})` : undefined,
                  }"
                />
                <ChevronDown class="size-3 opacity-60" />
              </Button>
            </PopoverTrigger>
            <PopoverContent align="start" class="w-56 p-2.5" @open-auto-focus.prevent>
              <div class="grid gap-2.5">
                <div>
                  <p class="mb-1.5 text-[11px] font-medium text-muted-foreground">Text color</p>
                  <div class="grid grid-cols-5 gap-1">
                    <button
                      type="button" title="Default" aria-label="Default text color"
                      class="grid size-7 place-items-center rounded border text-xs font-medium hover:bg-accent"
                      :class="!activeTextColor && 'ring-2 ring-ring'"
                      @click="setTextColor(null)"
                    >A</button>
                    <button
                      v-for="c in NOTE_COLORS" :key="c.id" type="button" :title="c.label" :aria-label="`${c.label} text`"
                      class="grid size-7 place-items-center rounded border text-xs font-medium hover:bg-accent"
                      :class="activeTextColor === c.id && 'ring-2 ring-ring'"
                      :style="{ color: `var(--note-text-${c.id})` }"
                      @click="setTextColor(c.id)"
                    >A</button>
                  </div>
                </div>
                <div>
                  <p class="mb-1.5 text-[11px] font-medium text-muted-foreground">Highlight</p>
                  <div class="grid grid-cols-5 gap-1">
                    <button
                      type="button" title="None" aria-label="No highlight"
                      class="grid size-7 place-items-center rounded border text-muted-foreground hover:bg-accent"
                      :class="!activeHighlight && 'ring-2 ring-ring'"
                      @click="setHighlight(null)"
                    ><X class="size-3.5" /></button>
                    <button
                      v-for="c in NOTE_COLORS" :key="c.id" type="button" :title="c.label" :aria-label="`${c.label} highlight`"
                      class="size-7 rounded border hover:opacity-80"
                      :class="activeHighlight === c.id && 'ring-2 ring-ring'"
                      :style="{ backgroundColor: `var(--note-hl-${c.id})` }"
                      @click="setHighlight(c.id)"
                    />
                  </div>
                </div>
              </div>
            </PopoverContent>
          </Popover>
          <Popover v-model:open="fontMenuOpen">
            <PopoverTrigger as-child>
              <Button
                variant="ghost" size="xs" class="gap-1 px-2 text-xs font-normal" aria-label="Font family" title="Font"
                :class="activeFont !== 'sans' && 'bg-accent'"
              >
                <span :style="{ fontFamily: EDITOR_FONTS.find((f) => f.id === activeFont)?.css || undefined }">{{ activeFontLabel }}</span>
                <ChevronDown class="size-3 opacity-60" />
              </Button>
            </PopoverTrigger>
            <PopoverContent align="start" class="w-36 p-1" @open-auto-focus.prevent>
              <button
                v-for="f in EDITOR_FONTS" :key="f.id" type="button"
                class="flex w-full items-center justify-between rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
                :style="{ fontFamily: f.css || undefined }"
                @click="setFont(f.id)"
              >
                <span>{{ f.label }}</span>
                <Check v-if="activeFont === f.id" class="size-3.5 text-muted-foreground" />
              </button>
            </PopoverContent>
          </Popover>
          <Separator orientation="vertical" class="mx-0.5 h-5!" />
          <Button variant="ghost" size="sm" class="text-ai-500 hover:bg-ai-50 hover:text-ai-700" title="Add an AI margin note (⌘K)" @click="requestWhisper(editor)">
            <Sparkles />Ask AI
          </Button>
        </BubbleMenu>
        <BlockToolbar v-if="editor && column && !readOnly" :editor="editor" :column="column" />
        <FindReplaceBar v-if="editor" ref="findBar" :editor="editor" :read-only="readOnly" />
        <MathPopover v-if="editor && column && !readOnly" :editor="editor" :column="column" />
        <LinkHoverCard v-if="editor && column" :editor="editor" :column="column" :read-only="readOnly" />
        <EditorContent :editor="editor" />
        <MarginWhispers v-if="editor && column" :editor="editor" :column="column" />
      </div>
    </div>
  </main>
</template>
