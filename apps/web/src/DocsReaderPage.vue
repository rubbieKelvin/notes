<script setup lang="ts">
import {
  ArrowLeft, ArrowRight, BookOpen, ChevronDown, ChevronRight, FileText, Menu, Moon, Search, Sun, X,
} from '@lucide/vue'
import { Editor, EditorContent } from '@tiptap/vue-3'
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import * as Y from 'yjs'
import { api, ApiError, errorText } from './api'
import { canvasesOf } from './editor/canvas/store'
import { noteExtensions } from './editor/extensions'
import LinkHoverCard from './editor/LinkHoverCard.vue'
import TableOfContents from './editor/TableOfContents.vue'
import NoteSkeleton from './NoteSkeleton.vue'
import { buildTree, flattenReadingOrder, type PublishedTreeItem, type SearchHit, type SpaceReadResponse, type TreeNode } from './spaces'
import { useTheme } from './theme'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent } from '@/components/ui/dialog'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'

const props = defineProps<{ username: string; siteSlug: string; initialPageSlug?: string }>()
const { isDark, toggle: toggleTheme } = useTheme()

const data = ref<SpaceReadResponse>()
const loading = ref(true)
const missing = ref(false)
const error = ref('')
const mobileNavOpen = ref(false)
const collapsed = ref(new Set<string>())
const column = ref<HTMLElement>()

const activeVersion = ref<string>(new URLSearchParams(location.search).get('v') ?? '')
const activePageSlug = ref<string>(props.initialPageSlug ?? '')

const editor = shallowRef<Editor>()
let currentYdoc: Y.Doc | null = null

function mountReadOnlyDoc(b64State: string, pageId: string) {
  editor.value?.destroy()
  currentYdoc?.destroy()

  const ydoc = new Y.Doc()
  canvasesOf(ydoc)
  if (b64State) {
    Y.applyUpdate(ydoc, Uint8Array.from(atob(b64State), (c) => c.charCodeAt(0)))
  }
  currentYdoc = ydoc
  const ed = new Editor({
    editable: false,
    editorProps: { attributes: { class: 'prose prose-stone dark:prose-invert max-w-none' } },
    extensions: noteExtensions({
      ydoc,
      provider: null,
      docId: pageId,
      readOnly: true,
      field: 'default',
      editor: () => editor.value,
    }),
  })
  editor.value = ed
}

async function fetchPage(pageSlug?: string, versionLabel?: string, push = false) {
  loading.value = !data.value
  try {
    const params = new URLSearchParams()
    if (versionLabel) params.set('v', versionLabel)
    if (pageSlug) params.set('page', pageSlug)
    const qs = params.toString() ? `?${params.toString()}` : ''
    const res = await api<SpaceReadResponse>(`/v1/spaces/read/@${props.username}/${props.siteSlug}${qs}`)
    data.value = res
    activeVersion.value = res.version.label
    if (res.page) {
      activePageSlug.value = res.page.slug
      mountReadOnlyDoc(res.page.state, res.page.page_id)
      document.title = `${res.page.title} · ${res.space.title}`
      const targetPath = `/docs/@${res.space.owner_username}/${res.space.slug}/${res.page.slug}`
      const verQuery = res.versions.length > 1 && res.version.label !== res.versions[0]?.label ? `?v=${encodeURIComponent(res.version.label)}` : ''
      if (push) history.pushState(null, '', `${targetPath}${verQuery}`)
      else history.replaceState(null, '', `${targetPath}${verQuery}`)
      window.scrollTo({ top: 0 })
    } else {
      document.title = res.space.title
    }
    mobileNavOpen.value = false
  } catch (e) {
    if (e instanceof ApiError && e.status === 404) missing.value = true
    else error.value = errorText(e)
  } finally {
    loading.value = false
  }
}

onMounted(() => fetchPage(props.initialPageSlug, activeVersion.value, false))
onBeforeUnmount(() => {
  editor.value?.destroy()
  currentYdoc?.destroy()
  window.removeEventListener('keydown', onGlobalKey)
})

const tree = computed(() =>
  data.value ? buildTree(data.value.tree, (i) => i.page_id, (i) => i.parent_page_id) : [],
)
const orderedPages = computed(() => flattenReadingOrder(tree.value, (i) => i.kind === 'page'))
const currentIdx = computed(() => orderedPages.value.findIndex((p) => p.slug === activePageSlug.value))
const prevPage = computed(() => (currentIdx.value > 0 ? orderedPages.value[currentIdx.value - 1] : null))
const nextPage = computed(() =>
  currentIdx.value >= 0 && currentIdx.value < orderedPages.value.length - 1
    ? orderedPages.value[currentIdx.value + 1]
    : null,
)

const breadcrumb = computed(() => {
  if (!data.value?.page) return []
  const byId = new Map(data.value.tree.map((i) => [i.page_id, i]))
  const current = byId.get(data.value.page.page_id)
  const chain: PublishedTreeItem[] = []
  let p = current?.parent_page_id ? byId.get(current.parent_page_id) : undefined
  while (p) {
    chain.unshift(p)
    p = p.parent_page_id ? byId.get(p.parent_page_id) : undefined
  }
  return chain
})

type FlatRow = { node: TreeNode<PublishedTreeItem>; depth: number }
const visibleRows = computed(() => {
  const out: FlatRow[] = []
  const walk = (nodes: TreeNode<PublishedTreeItem>[], depth: number) => {
    for (const node of nodes) {
      out.push({ node, depth })
      if (!collapsed.value.has(node.item.page_id)) walk(node.children, depth + 1)
    }
  }
  walk(tree.value, 0)
  return out
})

function toggleSection(id: string) {
  const next = new Set(collapsed.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  collapsed.value = next
}

function switchVersion(label: string) {
  fetchPage(activePageSlug.value, label, true)
}

// ── Cross-page search (⌘K) ──
const searchOpen = ref(false)
const searchQuery = ref('')
const searchInput = ref<HTMLInputElement>()
const hits = ref<SearchHit[]>([])
const searching = ref(false)
const activeHit = ref(0)
let searchTimer: ReturnType<typeof setTimeout> | undefined

function onGlobalKey(e: KeyboardEvent) {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault()
    searchOpen.value = !searchOpen.value
  }
}
window.addEventListener('keydown', onGlobalKey)

watch(searchOpen, (open) => {
  if (open) {
    searchQuery.value = ''
    hits.value = []
    activeHit.value = 0
    nextTick(() => searchInput.value?.focus())
  }
})

watch(searchQuery, (q) => {
  clearTimeout(searchTimer)
  if (!q.trim()) {
    hits.value = []
    searching.value = false
    return
  }
  searching.value = true
  searchTimer = setTimeout(async () => {
    try {
      const params = new URLSearchParams({ q: q.trim() })
      if (activeVersion.value) params.set('v', activeVersion.value)
      hits.value = await api<SearchHit[]>(`/v1/spaces/read/@${props.username}/${props.siteSlug}/search?${params}`)
      activeHit.value = 0
    } catch {
      hits.value = []
    } finally {
      searching.value = false
    }
  }, 180)
})

function pickHit(h: SearchHit) {
  searchOpen.value = false
  fetchPage(h.slug, activeVersion.value, true)
}

function onSearchKey(e: KeyboardEvent) {
  const n = hits.value.length
  if (e.key === 'ArrowDown' && n) activeHit.value = (activeHit.value + 1) % n
  else if (e.key === 'ArrowUp' && n) activeHit.value = (activeHit.value - 1 + n) % n
  else if (e.key === 'Enter' && hits.value[activeHit.value]) pickHit(hits.value[activeHit.value])
  else return
  e.preventDefault()
}

/** Splits server `ts_headline` `<mark>...</mark>` into safe text/highlight spans without v-html. */
function parseSnippet(raw: string): { text: string; mark: boolean }[] {
  const parts: { text: string; mark: boolean }[] = []
  let rest = raw
  while (rest.length) {
    const start = rest.indexOf('<mark>')
    if (start < 0) {
      parts.push({ text: rest, mark: false })
      break
    }
    if (start > 0) parts.push({ text: rest.slice(0, start), mark: false })
    const end = rest.indexOf('</mark>', start + 6)
    if (end < 0) {
      parts.push({ text: rest.slice(start + 6), mark: false })
      break
    }
    parts.push({ text: rest.slice(start + 6, end), mark: true })
    rest = rest.slice(end + 7)
  }
  return parts
}
</script>

<template>
  <main v-if="missing" class="grid min-h-screen place-items-center p-6 text-center">
    <div class="max-w-sm">
      <h1 class="text-xl font-semibold">Documentation not found</h1>
      <p class="mt-2 text-sm text-muted-foreground">It may be private, unpublished, or the URL may have changed.</p>
      <Button as="a" href="/" variant="outline" size="sm" class="mt-4">Go home</Button>
    </div>
  </main>

  <p v-else-if="error" class="p-8 text-sm text-destructive" role="alert">{{ error }}</p>

  <div v-else class="flex min-h-screen flex-col">
    <!-- Top Bar -->
    <header class="sticky top-0 z-40 flex h-14 items-center gap-3 border-b bg-background/90 px-4 backdrop-blur">
      <Button variant="ghost" size="icon-sm" class="lg:hidden" aria-label="Toggle navigation" @click="mobileNavOpen = !mobileNavOpen">
        <X v-if="mobileNavOpen" class="size-4" />
        <Menu v-else class="size-4" />
      </Button>

      <a
        v-if="data"
        :href="`/docs/@${data.space.owner_username}/${data.space.slug}`"
        class="flex min-w-0 items-center gap-2.5"
        @click.prevent="orderedPages[0] && fetchPage(orderedPages[0].slug, activeVersion, true)"
      >
        <span
          class="grid size-7 shrink-0 place-items-center rounded-md text-sm text-white"
          :style="{ background: data.space.accent_color || '#2563eb' }"
        >
          <span v-if="data.space.icon">{{ data.space.icon }}</span>
          <BookOpen v-else class="size-4" />
        </span>
        <span class="truncate text-sm font-semibold">{{ data.space.title }}</span>
      </a>

      <DropdownMenu v-if="data && data.versions.length > 1" :modal="false">
        <DropdownMenuTrigger as-child>
          <Button variant="outline" size="xs" class="gap-1 text-xs">
            {{ data.version.label }}<ChevronDown class="size-3" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start">
          <DropdownMenuItem v-for="v in data.versions" :key="v.id" @select="switchVersion(v.label)">
            {{ v.label }}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      <span v-else-if="data" class="rounded bg-muted px-1.5 py-0.5 text-[11px] font-medium text-muted-foreground">
        {{ data.version.label }}
      </span>

      <div class="ml-auto flex items-center gap-2">
        <Button
          variant="outline"
          size="sm"
          class="h-8 gap-2 px-3 text-xs text-muted-foreground"
          @click="searchOpen = true"
        >
          <Search class="size-3.5" />
          <span class="hidden sm:inline">Search docs…</span>
          <kbd class="hidden rounded border bg-muted px-1.5 py-0.5 font-mono text-[10px] sm:inline">⌘K</kbd>
        </Button>
        <Button variant="ghost" size="icon-sm" aria-label="Toggle theme" @click="toggleTheme">
          <Sun v-if="isDark" class="size-4" />
          <Moon v-else class="size-4" />
        </Button>
      </div>
    </header>

    <!-- 3-Column Body -->
    <div class="mx-auto flex w-full max-w-[90rem] flex-1">
      <!-- Left Sidebar -->
      <aside
        class="fixed inset-y-14 left-0 z-30 w-64 shrink-0 overflow-y-auto border-r bg-background p-4 transition-transform lg:sticky lg:top-14 lg:block lg:h-[calc(100vh-3.5rem)] lg:translate-x-0"
        :class="mobileNavOpen ? 'translate-x-0' : '-translate-x-full'"
      >
        <nav class="grid gap-0.5" aria-label="Documentation navigation">
          <div
            v-for="{ node, depth } in visibleRows"
            :key="node.item.page_id"
            :style="{ paddingLeft: `${depth * 12}px` }"
          >
            <button
              v-if="node.item.kind === 'section'"
              type="button"
              class="mt-3 mb-1 flex w-full items-center gap-1.5 px-2 py-1 text-left text-xs font-semibold tracking-wide text-foreground/80 uppercase hover:text-foreground"
              @click="toggleSection(node.item.page_id)"
            >
              <ChevronRight v-if="collapsed.has(node.item.page_id)" class="size-3.5 shrink-0" />
              <ChevronDown v-else class="size-3.5 shrink-0" />
              <span class="truncate">{{ node.item.title }}</span>
            </button>
            <a
              v-else
              :href="`/docs/@${username}/${siteSlug}/${node.item.slug}`"
              class="flex items-center gap-2 rounded-md px-2.5 py-1.5 text-sm transition-colors"
              :class="activePageSlug === node.item.slug
                ? 'bg-accent font-medium text-foreground'
                : 'text-muted-foreground hover:bg-accent/50 hover:text-foreground'"
              :style="activePageSlug === node.item.slug && data?.space.accent_color ? { color: data.space.accent_color } : undefined"
              @click.prevent="fetchPage(node.item.slug, activeVersion, true)"
            >
              <span class="truncate">{{ node.item.title }}</span>
            </a>
          </div>
        </nav>
      </aside>

      <!-- Center Content -->
      <main class="min-w-0 flex-1 px-6 py-10 sm:px-12">
        <div ref="column" class="mx-auto max-w-3xl">
          <NoteSkeleton v-if="loading" />
          <template v-else-if="data?.page">
            <div v-if="breadcrumb.length" class="mb-3 flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
              <template v-for="(b, idx) in breadcrumb" :key="b.page_id">
                <span v-if="idx > 0">/</span>
                <span>{{ b.title }}</span>
              </template>
            </div>
            <h1 class="mb-8 text-3xl font-bold tracking-tight sm:text-4xl">{{ data.page.title }}</h1>
            <EditorContent v-if="editor" :editor="editor" />
            <LinkHoverCard v-if="editor && column" :editor="editor" :column="column" read-only />

            <!-- Prev / Next Cards -->
            <div v-if="prevPage || nextPage" class="mt-14 grid grid-cols-1 gap-4 border-t pt-6 sm:grid-cols-2">
              <a
                v-if="prevPage"
                :href="`/docs/@${username}/${siteSlug}/${prevPage.slug}`"
                class="group flex flex-col gap-1 rounded-lg border p-4 transition-colors hover:border-foreground/30 hover:bg-accent/30"
                @click.prevent="fetchPage(prevPage.slug, activeVersion, true)"
              >
                <span class="flex items-center gap-1 text-xs text-muted-foreground">
                  <ArrowLeft class="size-3.5 transition-transform group-hover:-translate-x-0.5" />Previous
                </span>
                <span class="truncate text-sm font-medium">{{ prevPage.title }}</span>
              </a>
              <span v-else />
              <a
                v-if="nextPage"
                :href="`/docs/@${username}/${siteSlug}/${nextPage.slug}`"
                class="group flex flex-col items-end gap-1 rounded-lg border p-4 text-right transition-colors hover:border-foreground/30 hover:bg-accent/30"
                @click.prevent="fetchPage(nextPage.slug, activeVersion, true)"
              >
                <span class="flex items-center gap-1 text-xs text-muted-foreground">
                  Next<ArrowRight class="size-3.5 transition-transform group-hover:translate-x-0.5" />
                </span>
                <span class="truncate text-sm font-medium">{{ nextPage.title }}</span>
              </a>
            </div>
          </template>
          <p v-else class="py-12 text-center text-sm text-muted-foreground">This documentation version has no pages yet.</p>
        </div>
      </main>

      <!-- Right "On this page" TOC -->
      <aside class="hidden w-56 shrink-0 py-10 pr-6 xl:block">
        <div class="sticky top-20">
          <TableOfContents v-if="editor && !loading" :editor="editor" />
        </div>
      </aside>
    </div>
  </div>

  <!-- ⌘K Cross-Page Search Modal -->
  <Dialog v-model:open="searchOpen">
    <DialogContent class="gap-0 overflow-hidden p-0 sm:max-w-xl" :show-close-button="false">
      <div class="flex items-center gap-2 border-b px-3.5">
        <Search class="size-4 shrink-0 text-muted-foreground" />
        <input
          ref="searchInput"
          v-model="searchQuery"
          type="text"
          placeholder="Search documentation…"
          aria-label="Search documentation"
          class="h-12 flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
          @keydown="onSearchKey"
        />
        <kbd class="rounded border bg-muted px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground">ESC</kbd>
      </div>
      <div class="max-h-80 overflow-y-auto p-2">
        <p v-if="!searchQuery.trim()" class="py-8 text-center text-xs text-muted-foreground">
          Type to search across all pages in {{ data?.space.title }}.
        </p>
        <p v-else-if="searching" class="py-8 text-center text-xs text-muted-foreground">Searching…</p>
        <p v-else-if="!hits.length" class="py-8 text-center text-xs text-muted-foreground">No matching pages found.</p>
        <button
          v-for="(h, i) in hits"
          :key="h.page_id"
          type="button"
          class="flex w-full flex-col gap-1 rounded-md px-3 py-2.5 text-left transition-colors"
          :class="i === activeHit ? 'bg-accent text-accent-foreground' : 'hover:bg-accent/50'"
          @pointerenter="activeHit = i"
          @click="pickHit(h)"
        >
          <div class="flex items-center gap-2">
            <FileText class="size-3.5 shrink-0 text-muted-foreground" />
            <span class="truncate text-sm font-medium">{{ h.title }}</span>
            <span v-if="h.section_title" class="ml-auto shrink-0 rounded bg-muted px-1.5 py-0.5 text-[10px] text-muted-foreground">
              {{ h.section_title }}
            </span>
          </div>
          <p v-if="h.snippet" class="line-clamp-2 pl-5.5 text-xs text-muted-foreground">
            <template v-for="(seg, si) in parseSnippet(h.snippet)" :key="si">
              <mark v-if="seg.mark" class="rounded bg-primary/15 px-0.5 text-foreground">{{ seg.text }}</mark>
              <template v-else>{{ seg.text }}</template>
            </template>
          </p>
        </button>
      </div>
    </DialogContent>
  </Dialog>
</template>
