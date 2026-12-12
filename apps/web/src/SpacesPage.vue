<script setup lang="ts">
import { BookOpen, ExternalLink, Globe, Lock, Plus, Search } from '@lucide/vue'
import { computed, onMounted, ref } from 'vue'
import { api, errorText, type Me } from './api'
import { ago } from './noteArt'
import type { SpaceSummary } from './spaces'
import UserMenu from './UserMenu.vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { toast } from './ui/feedback'

defineProps<{ me: Me }>()
document.title = 'Docs · opennotes'

const spaces = ref<SpaceSummary[]>([])
const loading = ref(true)
const query = ref('')

const createOpen = ref(false)
const newTitle = ref('')
const newDesc = ref('')
const newAccent = ref('#2563eb')
const creating = ref(false)

onMounted(async () => {
  try {
    spaces.value = await api<SpaceSummary[]>('/v1/spaces')
  } catch (e) {
    toast(errorText(e), 'error')
  } finally {
    loading.value = false
  }
})

const shown = computed(() => {
  const q = query.value.trim().toLowerCase()
  return q
    ? spaces.value.filter((s) =>
        s.title.toLowerCase().includes(q) || s.description.toLowerCase().includes(q) || s.slug.toLowerCase().includes(q),
      )
    : spaces.value
})

const sections = computed(() => [
  { label: 'Your documentation', items: shown.value.filter((s) => s.role === 'owner') },
  { label: 'Shared with you', items: shown.value.filter((s) => s.role !== 'owner') },
].filter((sec) => sec.items.length))

function openCreate() {
  newTitle.value = query.value.trim() && !shown.value.length ? query.value.trim() : ''
  newDesc.value = ''
  createOpen.value = true
}

async function createSpace() {
  creating.value = true
  try {
    const res = await api<{ id: string }>('/v1/spaces', {
      body: { title: newTitle.value, description: newDesc.value, accent_color: newAccent.value },
    })
    location.assign(`/spaces/${res.id}`)
  } catch (e) {
    toast(errorText(e), 'error')
    creating.value = false
  }
}

const readerHref = (s: SpaceSummary) =>
  s.owner_username ? `/docs/@${s.owner_username}/${s.slug}` : ''
</script>

<template>
  <header class="sticky top-0 z-40 flex flex-wrap items-center gap-2 border-b bg-background/85 px-3 py-2.5 backdrop-blur sm:flex-nowrap sm:gap-3 sm:px-4 sm:py-3">
    <UserMenu :me="me" />
    <h1 class="text-sm font-medium">Documentation</h1>
    <div class="flex w-full items-center gap-2 sm:ml-auto sm:w-auto">
      <label class="flex h-8 min-w-0 flex-1 items-center gap-2 rounded-md border bg-background px-2.5 text-sm focus-within:ring-2 focus-within:ring-ring/40 sm:flex-initial">
        <Search class="size-4 shrink-0 text-muted-foreground" />
        <input v-model="query" placeholder="Search docs…" aria-label="Search documentation spaces" class="w-full min-w-0 bg-transparent outline-none placeholder:text-muted-foreground sm:w-48" />
      </label>
      <Button size="sm" @click="openCreate"><Plus /><span class="hidden sm:inline">New documentation</span><span class="sm:hidden">New</span></Button>
    </div>
  </header>

  <main class="mx-auto max-w-6xl p-4 sm:p-6">
    <p v-if="loading" class="py-20 text-center text-sm text-muted-foreground">Loading documentation…</p>
    <div v-else-if="!shown.length" class="py-20 text-center">
      <BookOpen class="mx-auto size-10 text-muted-foreground/40" />
      <p class="mt-3 text-sm text-muted-foreground">
        {{ query.trim() ? 'No documentation spaces match.' : 'No documentation spaces yet. Create one to organize pages, sections, and publish versioned docs.' }}
      </p>
      <Button v-if="!query.trim()" size="sm" class="mt-4" @click="openCreate"><Plus />Create documentation</Button>
    </div>

    <section v-for="sec in sections" :key="sec.label" class="mb-10">
      <h2 v-if="sections.length > 1" class="mb-3 text-sm text-muted-foreground">{{ sec.label }}</h2>
      <ul class="grid grid-cols-[repeat(auto-fill,minmax(17rem,1fr))] gap-4">
        <li v-for="s in sec.items" :key="s.id" class="group flex flex-col overflow-hidden rounded-lg border bg-card transition-shadow hover:shadow-md">
          <a
            :href="s.role === 'view' && s.published_version_label && readerHref(s) ? readerHref(s) : `/spaces/${s.id}`"
            class="flex flex-1 flex-col p-4 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
          >
            <div class="flex items-start gap-3">
              <div
                class="grid size-10 shrink-0 place-items-center rounded-lg text-lg text-white"
                :style="{ background: s.accent_color || '#2563eb' }"
              >
                <span v-if="s.icon">{{ s.icon }}</span>
                <BookOpen v-else class="size-5" />
              </div>
              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-1.5">
                  <h3 class="truncate text-sm font-semibold">{{ s.title }}</h3>
                </div>
                <p class="truncate text-xs text-muted-foreground">/{{ s.slug }}</p>
              </div>
            </div>
            <p class="mt-3 line-clamp-2 min-h-8 text-xs" :class="s.description ? 'text-muted-foreground' : 'text-muted-foreground/50 italic'">
              {{ s.description || 'No description' }}
            </p>
            <div class="mt-4 flex flex-wrap items-center gap-1.5">
              <Badge variant="secondary" class="gap-1 text-[11px]">
                <Globe v-if="s.is_public" class="size-3 text-emerald-600" />
                <Lock v-else class="size-3" />
                {{ s.is_public ? 'Public' : 'Private' }}
              </Badge>
              <Badge v-if="s.published_version_label" variant="outline" class="text-[11px]">
                {{ s.published_version_label }}
              </Badge>
              <Badge v-else variant="outline" class="text-[11px] text-muted-foreground">Draft</Badge>
              <span class="ml-auto text-[11px] text-muted-foreground">{{ s.page_count }} {{ s.page_count === 1 ? 'page' : 'pages' }}</span>
            </div>
          </a>
          <div class="flex items-center justify-between border-t bg-muted/30 px-4 py-2 text-[11px] text-muted-foreground">
            <span>
              <template v-if="s.role !== 'owner'">{{ s.owner_name }} · </template>Updated {{ ago(s.updated_at) }}
            </span>
            <a
              v-if="s.published_version_label && readerHref(s)"
              :href="readerHref(s)"
              class="inline-flex items-center gap-1 font-medium text-foreground hover:underline"
            >
              Read <ExternalLink class="size-3" />
            </a>
          </div>
        </li>
      </ul>
    </section>
  </main>

  <Dialog v-model:open="createOpen">
    <DialogContent class="sm:max-w-md">
      <DialogHeader>
        <DialogTitle>New documentation</DialogTitle>
        <DialogDescription>Create a multi-page documentation space with sections, drafts, and versioned publishing.</DialogDescription>
      </DialogHeader>
      <form class="grid gap-4" @submit.prevent="createSpace">
        <div class="grid gap-1.5">
          <Label for="space-title">Title</Label>
          <Input id="space-title" v-model="newTitle" placeholder="e.g. Acme API Docs" autofocus />
        </div>
        <div class="grid gap-1.5">
          <Label for="space-desc">Description</Label>
          <Input id="space-desc" v-model="newDesc" placeholder="Short summary for readers (optional)" />
        </div>
        <div class="grid gap-1.5">
          <Label for="space-accent">Accent color</Label>
          <div class="flex items-center gap-2">
            <input id="space-accent" v-model="newAccent" type="color" class="h-9 w-12 cursor-pointer rounded border bg-transparent p-0.5" />
            <Input v-model="newAccent" class="font-mono text-xs" />
          </div>
        </div>
        <DialogFooter>
          <Button type="button" variant="ghost" @click="createOpen = false">Cancel</Button>
          <Button type="submit" :disabled="creating">{{ creating ? 'Creating…' : 'Create' }}</Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>
</template>
