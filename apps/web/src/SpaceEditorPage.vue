<script setup lang="ts">
import {
  ArrowDown, ArrowLeft, ArrowUp, BookOpen, ChevronDown, ChevronRight, Copy, Ellipsis,
  FilePlus2, FileText, FolderPlus, Globe, Import, Lock, Menu, Pencil, Rocket, Settings, Share2, Trash2, X,
} from '@lucide/vue'
import { computed, onMounted, ref } from 'vue'
import { api, errorText, type DocInfo, type Me } from './api'
import { buildTree, flattenReadingOrder, type DraftPage, type SpaceShare, type SpaceSummary, type SpaceVersion, type TreeNode } from './spaces'
import SpacePageEditor from './SpacePageEditor.vue'
import UserMenu from './UserMenu.vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { confirmDialog, promptDialog, toast } from './ui/feedback'

const props = defineProps<{ me: Me; spaceId: string; initialPageId?: string }>()

const space = ref<SpaceSummary>()
const pages = ref<DraftPage[]>([])
const versions = ref<SpaceVersion[]>([])
const activePageId = ref<string>('')
const collapsed = ref(new Set<string>())
const mobileNavOpen = ref(false)
const loading = ref(true)
const missing = ref(false)

const syncLabel = ref('')
const syncCls = ref('bg-muted text-muted-foreground')

const canEdit = computed(() => space.value?.role === 'owner' || space.value?.role === 'edit')
const isOwner = computed(() => space.value?.role === 'owner')

const tree = computed(() => buildTree(pages.value, (p) => p.id, (p) => p.parent_id))
const orderedPages = computed(() => flattenReadingOrder(tree.value, (p) => p.kind === 'page'))
const activePage = computed(() => pages.value.find((p) => p.id === activePageId.value && p.kind === 'page'))

const readerUrl = computed(() =>
  space.value?.owner_username && versions.value.length
    ? `/docs/@${space.value.owner_username}/${space.value.slug}`
    : '',
)

function selectPage(p: DraftPage) {
  if (p.kind !== 'page') return
  activePageId.value = p.id
  mobileNavOpen.value = false
  history.replaceState(null, '', `/spaces/${props.spaceId}/${p.id}`)
}

function toggleSection(id: string) {
  const next = new Set(collapsed.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  collapsed.value = next
}

async function load() {
  loading.value = true
  try {
    const res = await api<{ space: SpaceSummary; pages: DraftPage[]; versions: SpaceVersion[] }>(`/v1/spaces/${props.spaceId}`)
    space.value = res.space
    pages.value = res.pages
    versions.value = res.versions
    document.title = `${res.space.title} · Docs · opennotes`
    const first = (props.initialPageId && res.pages.find((p) => p.id === props.initialPageId && p.kind === 'page'))
      || orderedPages.value[0]
    if (first) selectPage(first)
  } catch {
    missing.value = true
  } finally {
    loading.value = false
  }
}
onMounted(load)

async function addItem(kind: 'page' | 'section', parentId: string | null = null) {
  if (!canEdit.value) return
  const title = await promptDialog({
    title: kind === 'section' ? 'New section' : 'New page',
    label: 'Title',
    value: kind === 'section' ? 'Getting Started' : 'New Page',
    confirmLabel: 'Create',
  })
  if (title === null) return
  try {
    const created = await api<DraftPage>(`/v1/spaces/${props.spaceId}/pages`, {
      body: { kind, title, parent_id: parentId },
    })
    pages.value = [...pages.value, created]
    if (parentId) {
      const next = new Set(collapsed.value)
      next.delete(parentId)
      collapsed.value = next
    }
    if (created.kind === 'page') selectPage(created)
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

async function renameItem(p: DraftPage) {
  if (!canEdit.value) return
  const title = await promptDialog({ title: `Rename ${p.kind}`, label: 'Title', value: p.title, confirmLabel: 'Save' })
  if (title === null || !title.trim()) return
  try {
    const updated = await api<DraftPage>(`/v1/spaces/${props.spaceId}/pages/${p.id}`, {
      method: 'PATCH',
      body: { title: title.trim() },
    })
    pages.value = pages.value.map((x) => (x.id === p.id ? updated : x))
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

async function editSlug(p: DraftPage) {
  if (!canEdit.value) return
  const slug = await promptDialog({ title: 'Edit URL slug', label: 'Slug', value: p.slug, confirmLabel: 'Save' })
  if (slug === null || !slug.trim()) return
  try {
    const updated = await api<DraftPage>(`/v1/spaces/${props.spaceId}/pages/${p.id}`, {
      method: 'PATCH',
      body: { slug: slug.trim() },
    })
    pages.value = pages.value.map((x) => (x.id === p.id ? updated : x))
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

async function moveSibling(p: DraftPage, dir: -1 | 1) {
  if (!canEdit.value) return
  const siblings = pages.value.filter((x) => x.parent_id === p.parent_id).sort((a, b) => a.position - b.position)
  const idx = siblings.findIndex((x) => x.id === p.id)
  const targetIdx = idx + dir
  if (idx < 0 || targetIdx < 0 || targetIdx >= siblings.length) return
  const reordered = siblings.slice()
  const [moved] = reordered.splice(idx, 1)
  reordered.splice(targetIdx, 0, moved)
  const items = reordered.map((x, i) => ({ id: x.id, parent_id: x.parent_id, position: i }))
  const posMap = new Map(items.map((x) => [x.id, x.position]))
  pages.value = pages.value.map((x) => (posMap.has(x.id) ? { ...x, position: posMap.get(x.id)! } : x))
    .sort((a, b) => a.position - b.position)
  try {
    await api(`/v1/spaces/${props.spaceId}/pages/reorder`, { body: { items } })
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

async function deleteItem(p: DraftPage) {
  if (!canEdit.value) return
  const msg = p.kind === 'section'
    ? `Delete section “${p.title}” and all pages inside it?`
    : `Delete page “${p.title}”?`
  if (!(await confirmDialog({ title: 'Delete?', body: msg, confirmLabel: 'Delete', danger: true }))) return
  try {
    await api(`/v1/spaces/${props.spaceId}/pages/${p.id}`, { method: 'DELETE' })
    const removedIds = new Set<string>([p.id])
    // Collect descendants locally for immediate UI update
    let changed = true
    while (changed) {
      changed = false
      for (const x of pages.value) {
        if (x.parent_id && removedIds.has(x.parent_id) && !removedIds.has(x.id)) {
          removedIds.add(x.id)
          changed = true
        }
      }
    }
    pages.value = pages.value.filter((x) => !removedIds.has(x.id))
    if (removedIds.has(activePageId.value)) {
      const next = orderedPages.value[0]
      activePageId.value = next?.id ?? ''
    }
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

// ── Import existing note ──
const importOpen = ref(false)
const myDocs = ref<DocInfo[]>([])
const importQuery = ref('')
const importingId = ref('')
const filteredDocs = computed(() => {
  const q = importQuery.value.trim().toLowerCase()
  return q ? myDocs.value.filter((d) => d.title.toLowerCase().includes(q)) : myDocs.value
})

async function openImport() {
  importOpen.value = true
  importQuery.value = ''
  try {
    myDocs.value = await api<DocInfo[]>('/v1/docs')
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

async function importNote(d: DocInfo) {
  importingId.value = d.id
  try {
    const created = await api<DraftPage>(`/v1/spaces/${props.spaceId}/pages`, {
      body: { kind: 'page', title: d.title, source_doc_id: d.id },
    })
    pages.value = [...pages.value, created]
    importOpen.value = false
    selectPage(created)
    toast(`Imported “${created.title}”`)
  } catch (e) {
    toast(errorText(e), 'error')
  } finally {
    importingId.value = ''
  }
}

// ── Publish dialog ──
const publishOpen = ref(false)
const publishMode = ref<'update' | 'new'>('update')
const newVersionLabel = ref('')
const publishing = ref(false)

function openPublish() {
  publishMode.value = versions.value.length ? 'update' : 'new'
  newVersionLabel.value = `v${versions.value.length + 1}.0`
  publishOpen.value = true
}

async function doPublish() {
  publishing.value = true
  try {
    const ver = await api<SpaceVersion>(`/v1/spaces/${props.spaceId}/publish`, {
      body: {
        mode: publishMode.value,
        version_id: publishMode.value === 'update' ? space.value?.default_version_id : undefined,
        label: publishMode.value === 'new' ? newVersionLabel.value : undefined,
      },
    })
    const idx = versions.value.findIndex((v) => v.id === ver.id)
    if (idx >= 0) versions.value[idx] = ver
    else versions.value = [ver, ...versions.value]
    if (space.value) {
      space.value.default_version_id = ver.id
      space.value.published_version_label = ver.label
    }
    publishOpen.value = false
    toast(`Published ${ver.label}`)
  } catch (e) {
    toast(errorText(e), 'error')
  } finally {
    publishing.value = false
  }
}

async function setDefaultVersion(verId: string) {
  try {
    await api(`/v1/spaces/${props.spaceId}`, { method: 'PATCH', body: { default_version_id: verId } })
    if (space.value) {
      space.value.default_version_id = verId
      space.value.published_version_label = versions.value.find((v) => v.id === verId)?.label ?? null
    }
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

async function deleteVersion(v: SpaceVersion) {
  if (!(await confirmDialog({ title: `Delete ${v.label}?`, body: 'Readers will no longer be able to view this published snapshot.', confirmLabel: 'Delete', danger: true }))) return
  try {
    await api(`/v1/spaces/${props.spaceId}/versions/${v.id}`, { method: 'DELETE' })
    versions.value = versions.value.filter((x) => x.id !== v.id)
    if (space.value?.default_version_id === v.id) {
      space.value.default_version_id = versions.value[0]?.id ?? null
      space.value.published_version_label = versions.value[0]?.label ?? null
    }
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

// ── Share dialog ──
const shareOpen = ref(false)
const shares = ref<SpaceShare[]>([])
const inviteEmail = ref('')
const inviteRole = ref<'view' | 'edit'>('view')

async function openShare() {
  shareOpen.value = true
  try {
    const res = await api<{ shares: SpaceShare[]; is_public: boolean }>(`/v1/spaces/${props.spaceId}/shares`)
    shares.value = res.shares
    if (space.value) space.value.is_public = res.is_public
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

async function togglePublic(val: boolean) {
  if (!space.value) return
  try {
    await api(`/v1/spaces/${props.spaceId}`, { method: 'PATCH', body: { is_public: val } })
    space.value.is_public = val
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

async function sendInvite() {
  if (!inviteEmail.value.trim()) return
  try {
    await api(`/v1/spaces/${props.spaceId}/shares`, {
      body: { email: inviteEmail.value.trim(), role: inviteRole.value },
    })
    inviteEmail.value = ''
    await openShare()
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

async function revokeShare(email: string) {
  try {
    await api(`/v1/spaces/${props.spaceId}/shares/${encodeURIComponent(email)}`, { method: 'DELETE' })
    shares.value = shares.value.filter((s) => s.email !== email)
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

function copyReaderLink() {
  if (!readerUrl.value) return
  navigator.clipboard.writeText(`${location.origin}${readerUrl.value}`)
  toast('Link copied')
}

// ── Settings dialog ──
const settingsOpen = ref(false)
const editTitle = ref('')
const editSpaceSlug = ref('')
const editDesc = ref('')
const editIcon = ref('')
const editAccent = ref('')
const savingSettings = ref(false)

function openSettings() {
  if (!space.value) return
  editTitle.value = space.value.title
  editSpaceSlug.value = space.value.slug
  editDesc.value = space.value.description
  editIcon.value = space.value.icon
  editAccent.value = space.value.accent_color || '#2563eb'
  settingsOpen.value = true
}

async function saveSettings() {
  if (!space.value) return
  savingSettings.value = true
  try {
    const res = await api<{ ok: boolean; slug: string }>(`/v1/spaces/${props.spaceId}`, {
      method: 'PATCH',
      body: {
        title: editTitle.value,
        slug: editSpaceSlug.value,
        description: editDesc.value,
        icon: editIcon.value,
        accent_color: editAccent.value,
      },
    })
    space.value.title = editTitle.value.trim() || space.value.title
    space.value.slug = res.slug
    space.value.description = editDesc.value.trim()
    space.value.icon = editIcon.value.trim()
    space.value.accent_color = editAccent.value.trim()
    document.title = `${space.value.title} · Docs · opennotes`
    settingsOpen.value = false
    toast('Settings saved')
  } catch (e) {
    toast(errorText(e), 'error')
  } finally {
    savingSettings.value = false
  }
}

async function deleteSpace() {
  if (!space.value) return
  if (!(await confirmDialog({
    title: `Delete “${space.value.title}”?`,
    body: 'All pages, drafts, and published versions in this documentation space will be permanently deleted.',
    confirmLabel: 'Delete documentation',
    danger: true,
  }))) return
  try {
    await api(`/v1/spaces/${props.spaceId}`, { method: 'DELETE' })
    location.assign('/spaces')
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

// Flatten visible tree rows for clean template rendering with indentation depth
type FlatRow = { node: TreeNode<DraftPage>; depth: number }
const visibleRows = computed(() => {
  const out: FlatRow[] = []
  const walk = (nodes: TreeNode<DraftPage>[], depth: number) => {
    for (const node of nodes) {
      out.push({ node, depth })
      if (!collapsed.value.has(node.item.id)) walk(node.children, depth + 1)
    }
  }
  walk(tree.value, 0)
  return out
})
</script>

<template>
  <main v-if="missing" class="grid min-h-screen place-items-center p-6 text-center">
    <div class="max-w-sm">
      <h1 class="text-xl font-semibold">Documentation not found</h1>
      <p class="mt-2 text-sm text-muted-foreground">It may have been deleted or you don't have access.</p>
      <Button as="a" href="/spaces" variant="outline" size="sm" class="mt-4">Back to Docs</Button>
    </div>
  </main>

  <div v-else class="flex min-h-screen flex-col">
    <header class="sticky top-0 z-40 flex h-13 items-center gap-1.5 border-b bg-background/90 px-2.5 backdrop-blur sm:gap-2 sm:px-3">
      <Button variant="ghost" size="icon-xs" class="lg:hidden" aria-label="Toggle pages" @click="mobileNavOpen = !mobileNavOpen">
        <X v-if="mobileNavOpen" class="size-4" />
        <Menu v-else class="size-4" />
      </Button>
      <UserMenu :me="me" />
      <Button as="a" href="/spaces" variant="ghost" size="icon-xs" aria-label="All documentation" title="All documentation">
        <ArrowLeft class="size-4" />
      </Button>
      <div v-if="space" class="flex min-w-0 items-center gap-2">
        <span
          class="grid size-6 shrink-0 place-items-center rounded text-xs text-white"
          :style="{ background: space.accent_color || '#2563eb' }"
        >
          <span v-if="space.icon">{{ space.icon }}</span>
          <BookOpen v-else class="size-3.5" />
        </span>
        <span class="truncate text-sm font-medium">{{ space.title }}</span>
        <Badge v-if="syncLabel && activePage" variant="secondary" class="hidden text-[11px] sm:inline-flex" :class="syncCls">{{ syncLabel }}</Badge>
      </div>

      <div class="ml-auto flex shrink-0 items-center gap-1 sm:gap-1.5">
        <Button v-if="readerUrl" as="a" :href="readerUrl" target="_blank" variant="ghost" size="sm" class="gap-1.5 px-2 text-xs sm:px-3" :title="`View ${space?.published_version_label}`">
          <Globe v-if="space?.is_public" class="size-3.5 text-emerald-600" />
          <Lock v-else class="size-3.5" />
          <span class="hidden sm:inline">View {{ space?.published_version_label }}</span>
        </Button>
        <Button v-if="isOwner" variant="outline" size="sm" class="gap-1.5 px-2 sm:px-3" aria-label="Share" @click="openShare">
          <Share2 class="size-3.5" /><span class="hidden sm:inline">Share</span>
        </Button>
        <Button v-if="canEdit" variant="ghost" size="icon-sm" aria-label="Space settings" title="Space settings" @click="openSettings">
          <Settings class="size-4" />
        </Button>
        <Button v-if="canEdit" size="sm" class="gap-1.5 px-2.5 sm:px-3" aria-label="Publish" @click="openPublish">
          <Rocket class="size-3.5" /><span class="hidden sm:inline">Publish</span>
        </Button>
      </div>
    </header>

    <div class="relative flex min-h-0 flex-1">
      <div v-if="mobileNavOpen" class="fixed inset-0 top-13 z-20 bg-black/30 lg:hidden" @click="mobileNavOpen = false" />
      <aside
        class="fixed inset-y-13 bottom-0 left-0 z-30 flex w-68 shrink-0 flex-col border-r bg-background transition-transform lg:static lg:translate-x-0 lg:bg-muted/20"
        :class="mobileNavOpen ? 'translate-x-0' : '-translate-x-full'"
      >
        <div class="flex items-center justify-between border-b px-3 py-2">
          <span class="text-xs font-medium text-muted-foreground">Pages</span>
          <div v-if="canEdit" class="flex items-center gap-0.5">
            <Button variant="ghost" size="icon-xs" title="New page" aria-label="New page" @click="addItem('page')">
              <FilePlus2 class="size-3.5" />
            </Button>
            <Button variant="ghost" size="icon-xs" title="New section" aria-label="New section" @click="addItem('section')">
              <FolderPlus class="size-3.5" />
            </Button>
            <Button variant="ghost" size="icon-xs" title="Import existing note" aria-label="Import existing note" @click="openImport">
              <Import class="size-3.5" />
            </Button>
          </div>
        </div>

        <nav class="flex-1 overflow-y-auto p-2" aria-label="Documentation pages">
          <p v-if="loading" class="p-3 text-xs text-muted-foreground">Loading…</p>
          <p v-else-if="!visibleRows.length" class="p-3 text-xs text-muted-foreground">No pages yet.</p>
          <div
            v-for="{ node, depth } in visibleRows"
            :key="node.item.id"
            class="group flex items-center gap-1 rounded-md px-1.5 py-1 text-sm transition-colors"
            :class="node.item.kind === 'page' && activePageId === node.item.id
              ? 'bg-accent font-medium text-foreground'
              : 'text-muted-foreground hover:bg-accent/50 hover:text-foreground'"
            :style="{ paddingLeft: `${depth * 14 + 6}px` }"
          >
            <button
              v-if="node.item.kind === 'section' || node.children.length"
              type="button"
              class="grid size-5 shrink-0 place-items-center rounded hover:bg-accent"
              @click="toggleSection(node.item.id)"
            >
              <ChevronRight v-if="collapsed.has(node.item.id)" class="size-3.5" />
              <ChevronDown v-else class="size-3.5" />
            </button>
            <FileText v-else class="size-3.5 shrink-0 opacity-60" />

            <button
              type="button"
              class="min-w-0 flex-1 truncate text-left text-[13px]"
              :class="node.item.kind === 'section' && 'font-semibold tracking-tight text-foreground/80'"
              @click="node.item.kind === 'page' ? selectPage(node.item) : toggleSection(node.item.id)"
            >
              {{ node.item.title }}
            </button>

            <DropdownMenu v-if="canEdit" :modal="false">
              <DropdownMenuTrigger as-child>
                <Button variant="ghost" size="icon-xs" class="size-5 opacity-100 lg:opacity-0 lg:group-hover:opacity-100 focus-visible:opacity-100">
                  <Ellipsis class="size-3.5" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" class="w-44">
                <DropdownMenuItem @select="addItem('page', node.item.id)"><FilePlus2 />Add child page</DropdownMenuItem>
                <DropdownMenuItem @select="renameItem(node.item)"><Pencil />Rename</DropdownMenuItem>
                <DropdownMenuItem @select="editSlug(node.item)"><FileText />Edit slug</DropdownMenuItem>
                <DropdownMenuItem @select="moveSibling(node.item, -1)"><ArrowUp />Move up</DropdownMenuItem>
                <DropdownMenuItem @select="moveSibling(node.item, 1)"><ArrowDown />Move down</DropdownMenuItem>
                <DropdownMenuSeparator />
                <DropdownMenuItem class="text-destructive" @select="deleteItem(node.item)"><Trash2 />Delete</DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </div>
        </nav>
      </aside>

      <SpacePageEditor
        v-if="activePage?.doc_id"
        :key="activePage.doc_id"
        :me="me"
        :doc-id="activePage.doc_id"
        :page-title="activePage.title"
        :read-only="!canEdit"
        @status="(l, c) => { syncLabel = l; syncCls = c }"
      />
      <div v-else class="grid flex-1 place-items-center p-10 text-center text-sm text-muted-foreground">
        <div>
          <p>Select a page from the sidebar or create a new one.</p>
          <Button v-if="canEdit" size="sm" variant="outline" class="mt-3" @click="addItem('page')">
            <FilePlus2 class="size-4" />New page
          </Button>
        </div>
      </div>
    </div>
  </div>

  <!-- Import existing note dialog -->
  <Dialog v-model:open="importOpen">
    <DialogContent class="sm:max-w-md">
      <DialogHeader>
        <DialogTitle>Import note into documentation</DialogTitle>
        <DialogDescription>Copies an existing note's content into a new page in this space.</DialogDescription>
      </DialogHeader>
      <Input v-model="importQuery" placeholder="Filter notes…" autofocus />
      <div class="max-h-64 overflow-y-auto rounded-md border p-1">
        <button
          v-for="d in filteredDocs"
          :key="d.id"
          type="button"
          :disabled="!!importingId"
          class="flex w-full items-center gap-2 rounded-sm px-2.5 py-2 text-left text-sm hover:bg-accent"
          @click="importNote(d)"
        >
          <FileText class="size-4 shrink-0 text-muted-foreground" />
          <span class="min-w-0 flex-1 truncate">{{ d.title || 'Untitled' }}</span>
        </button>
        <p v-if="!filteredDocs.length" class="p-4 text-center text-xs text-muted-foreground">No notes found</p>
      </div>
    </DialogContent>
  </Dialog>

  <!-- Publish dialog -->
  <Dialog v-model:open="publishOpen">
    <DialogContent class="sm:max-w-md">
      <DialogHeader>
        <DialogTitle>Publish documentation</DialogTitle>
        <DialogDescription>Snapshot the current draft tree and pages so readers see the latest version.</DialogDescription>
      </DialogHeader>
      <div class="grid gap-4">
        <div v-if="versions.length" class="grid grid-cols-2 gap-2">
          <Button
            type="button"
            :variant="publishMode === 'update' ? 'default' : 'outline'"
            size="sm"
            @click="publishMode = 'update'"
          >
            Update {{ space?.published_version_label || versions[0].label }}
          </Button>
          <Button
            type="button"
            :variant="publishMode === 'new' ? 'default' : 'outline'"
            size="sm"
            @click="publishMode = 'new'"
          >
            New version
          </Button>
        </div>
        <div v-if="publishMode === 'new'" class="grid gap-1.5">
          <Label for="ver-label">Version label</Label>
          <Input id="ver-label" v-model="newVersionLabel" placeholder="e.g. v2.0" />
        </div>
        <div v-if="versions.length" class="grid gap-1.5">
          <Label>Published versions</Label>
          <div class="max-h-40 overflow-y-auto rounded-md border divide-y">
            <div v-for="v in versions" :key="v.id" class="flex items-center gap-2 px-3 py-2 text-xs">
              <span class="font-medium">{{ v.label }}</span>
              <Badge v-if="v.id === space?.default_version_id" variant="secondary" class="text-[10px]">Default</Badge>
              <div class="ml-auto flex items-center gap-1">
                <Button v-if="v.id !== space?.default_version_id" variant="ghost" size="xs" @click="setDefaultVersion(v.id)">Set default</Button>
                <Button variant="ghost" size="icon-xs" class="text-destructive" @click="deleteVersion(v)"><Trash2 class="size-3.5" /></Button>
              </div>
            </div>
          </div>
        </div>
      </div>
      <DialogFooter>
        <Button variant="ghost" @click="publishOpen = false">Cancel</Button>
        <Button :disabled="publishing" @click="doPublish">{{ publishing ? 'Publishing…' : 'Publish now' }}</Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>

  <!-- Share dialog -->
  <Dialog v-model:open="shareOpen">
    <DialogContent class="sm:max-w-lg">
      <DialogHeader>
        <DialogTitle>Share “{{ space?.title }}”</DialogTitle>
        <DialogDescription>Make these docs public on the web or invite specific teammates.</DialogDescription>
      </DialogHeader>
      <div class="grid gap-4">
        <div class="flex items-center justify-between rounded-lg border p-3">
          <div>
            <p class="text-sm font-medium">Public documentation</p>
            <p class="text-xs text-muted-foreground">Anyone with the link can read published versions.</p>
          </div>
          <Switch :model-value="!!space?.is_public" @update:model-value="togglePublic" />
        </div>

        <div v-if="readerUrl" class="flex items-center gap-2 rounded-md border bg-muted/40 px-3 py-2 text-xs">
          <span class="min-w-0 flex-1 truncate font-mono">{{ readerUrl }}</span>
          <Button variant="ghost" size="icon-xs" aria-label="Copy link" @click="copyReaderLink"><Copy class="size-3.5" /></Button>
        </div>

        <form class="flex gap-2" @submit.prevent="sendInvite">
          <Input v-model="inviteEmail" type="email" placeholder="teammate@company.com" class="flex-1" />
          <select v-model="inviteRole" class="rounded-md border bg-background px-2.5 text-sm">
            <option value="view">Can view</option>
            <option value="edit">Can edit</option>
          </select>
          <Button type="submit" size="sm">Invite</Button>
        </form>

        <div v-if="shares.length" class="divide-y rounded-md border">
          <div v-for="sh in shares" :key="sh.email" class="flex items-center gap-2 px-3 py-2 text-sm">
            <div class="min-w-0 flex-1">
              <p class="truncate font-medium">{{ sh.name || sh.email }}</p>
              <p v-if="sh.name" class="truncate text-xs text-muted-foreground">{{ sh.email }}</p>
            </div>
            <Badge variant="outline" class="text-xs">{{ sh.role === 'edit' ? 'Editor' : 'Viewer' }}</Badge>
            <Button variant="ghost" size="icon-xs" class="text-destructive" @click="revokeShare(sh.email)"><Trash2 class="size-3.5" /></Button>
          </div>
        </div>
      </div>
    </DialogContent>
  </Dialog>

  <!-- Settings dialog -->
  <Dialog v-model:open="settingsOpen">
    <DialogContent class="sm:max-w-md">
      <DialogHeader>
        <DialogTitle>Documentation settings</DialogTitle>
      </DialogHeader>
      <form class="grid gap-3" @submit.prevent="saveSettings">
        <div class="grid gap-1">
          <Label for="set-title">Title</Label>
          <Input id="set-title" v-model="editTitle" />
        </div>
        <div class="grid gap-1">
          <Label for="set-slug">URL slug</Label>
          <Input id="set-slug" v-model="editSpaceSlug" class="font-mono text-xs" />
        </div>
        <div class="grid gap-1">
          <Label for="set-desc">Description</Label>
          <Input id="set-desc" v-model="editDesc" />
        </div>
        <div class="grid grid-cols-2 gap-3">
          <div class="grid gap-1">
            <Label for="set-icon">Icon / Emoji</Label>
            <Input id="set-icon" v-model="editIcon" placeholder="e.g. 📘" />
          </div>
          <div class="grid gap-1">
            <Label for="set-accent">Accent color</Label>
            <div class="flex items-center gap-2">
              <input id="set-accent" v-model="editAccent" type="color" class="h-9 w-10 cursor-pointer rounded border bg-transparent p-0.5" />
              <Input v-model="editAccent" class="font-mono text-xs" />
            </div>
          </div>
        </div>
        <DialogFooter class="mt-2 flex items-center justify-between sm:justify-between">
          <Button v-if="isOwner" type="button" variant="destructive" size="sm" @click="deleteSpace">Delete</Button>
          <div class="flex gap-2">
            <Button type="button" variant="ghost" @click="settingsOpen = false">Cancel</Button>
            <Button type="submit" :disabled="savingSettings">{{ savingSettings ? 'Saving…' : 'Save' }}</Button>
          </div>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>
</template>
