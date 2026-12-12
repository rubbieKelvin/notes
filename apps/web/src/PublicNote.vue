<script setup lang="ts">
import { Moon, Sun } from '@lucide/vue'
import { EditorContent } from '@tiptap/vue-3'
import { onBeforeUnmount, ref } from 'vue'
import * as Y from 'yjs'
import { api, ApiError, errorText } from './api'
import { useTheme } from './theme'
import { noteExtensions } from './editor/extensions'
import { useTabEditor, useTabs } from './editor/tabs'
import NoteTabs from './NoteTabs.vue'
import NoteSkeleton from './NoteSkeleton.vue'
import LinkHoverCard from './editor/LinkHoverCard.vue'
import TableOfContents from './editor/TableOfContents.vue'
import { canvasesOf } from './editor/canvas/store'
import { ago } from './noteArt'
import { Button } from '@/components/ui/button'
import CommentsPanel from './CommentsPanel.vue'
import NoteReactions from './NoteReactions.vue'

/** A public note, read-only, for anyone (no account needed). */
const props = defineProps<{ username: string; id: string }>()
const { isDark, toggle: toggleTheme } = useTheme()
type PublicNote = { note: { title: string; description: string; updated_at: string }; owner: { name: string; username: string }; state: string }

const data = ref<PublicNote>()
const column = ref<HTMLElement>()
const missing = ref(false)
const error = ref('')
const ydoc = new Y.Doc()
canvasesOf(ydoc)
const { tabs, active } = useTabs(ydoc)
const editor = useTabEditor(active, (field) => ({ editable: false, editorProps: { attributes: { class: 'prose prose-stone dark:prose-invert max-w-none' } }, extensions: noteExtensions({ ydoc, provider: null, docId: props.id, readOnly: true, field, editor: () => editor.value }) }))

function setMeta(attr: 'name' | 'property', key: string, content: string) {
  let el = document.head.querySelector<HTMLMetaElement>(`meta[${attr}="${key}"]`)
  if (!el) {
    el = document.createElement('meta')
    el.setAttribute(attr, key)
    document.head.appendChild(el)
  }
  el.content = content
}

api<PublicNote>(`/v1/public/@${props.username}/${props.id}`)
  .then((d) => {
    Y.applyUpdate(ydoc, Uint8Array.from(atob(d.state), (c) => c.charCodeAt(0)))
    data.value = d
    const title = d.note.title || 'Untitled'
    const desc = d.note.description || `A public note by @${d.owner.username} on opennotes.`
    const thumb = `${location.origin}/v1/public/@${d.owner.username}/${props.id}/thumbnail`
    document.title = `${title} · ${d.owner.name}`
    setMeta('name', 'description', desc)
    setMeta('property', 'og:type', 'article')
    setMeta('property', 'og:title', title)
    setMeta('property', 'og:description', desc)
    setMeta('property', 'og:image', thumb)
    setMeta('name', 'twitter:card', 'summary_large_image')
    setMeta('name', 'twitter:title', title)
    setMeta('name', 'twitter:description', desc)
    setMeta('name', 'twitter:image', thumb)
  })
  .catch((e) => (e instanceof ApiError && e.status === 404 ? (missing.value = true) : (error.value = errorText(e))))

onBeforeUnmount(() => ydoc.destroy())
</script>

<template>
  <header class="flex items-center justify-between gap-2 px-3 py-2.5 text-sm sm:px-4 sm:py-3">
    <a v-if="data" :href="`/public/@${data.owner.username}`" class="flex min-w-0 items-center gap-2 rounded-full py-0.5 pr-3 pl-0.5 hover:bg-accent">
      <span class="grid size-7 shrink-0 place-items-center rounded-full bg-primary/10 text-xs uppercase text-primary">{{ data.owner.name[0] }}</span>
      <span class="truncate">{{ data.owner.name }}</span><span class="hidden text-muted-foreground sm:inline">@{{ data.owner.username }}</span>
    </a>
    <span v-else />
    <div class="flex shrink-0 items-center gap-1.5 sm:gap-2">
      <CommentsPanel v-if="data" :doc-id="id" />
      <Button variant="ghost" size="icon-sm" :aria-label="isDark ? 'Switch to light theme' : 'Switch to dark theme'" :title="isDark ? 'Light theme' : 'Dark theme'" @click="toggleTheme">
        <component :is="isDark ? Sun : Moon" class="size-4" />
      </Button>
      <Button as="a" href="/" variant="ghost" size="sm">opennotes</Button>
    </div>
  </header>

  <main v-if="data" ref="column" class="relative mx-auto max-w-[44rem] px-4 pt-8 pb-20 sm:px-6 sm:pt-12 sm:pb-24">
    <h1 class="text-2xl tracking-tight sm:text-4xl">{{ data.note.title || 'Untitled' }}</h1>
    <p v-if="data.note.description" class="mt-3 text-lg text-muted-foreground">{{ data.note.description }}</p>
    <p class="mt-4 text-xs text-muted-foreground">Updated {{ ago(data.note.updated_at) }}</p>
    <NoteReactions class="mt-4 mb-10" :doc-id="id" />
    <NoteTabs v-model="active" :ydoc="ydoc" :tabs="tabs" read-only />
    <LinkHoverCard v-if="editor && column" :editor="editor" :column="column" read-only />
    <EditorContent :key="active" :editor="editor" />
    <TableOfContents v-if="editor" :editor="editor" />
  </main>
  <main v-else-if="missing" class="grid min-h-[70vh] place-items-center px-6 text-center" role="alert">
    <div>
      <h1 class="text-xl">This note isn't public</h1>
      <p class="mt-2 text-sm text-muted-foreground">It may have been unpublished or deleted, or the link is wrong.</p>
    </div>
  </main>
  <p v-else-if="error" role="alert" class="p-8 text-sm text-destructive">Couldn't load this note: {{ error }}</p>
  <main v-else class="mx-auto max-w-[44rem] px-4 pt-8 pb-20 sm:px-6 sm:pt-12 sm:pb-24">
    <NoteSkeleton />
  </main>
</template>
