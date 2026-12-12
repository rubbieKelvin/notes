<script setup lang="ts">
import { Check, ChevronDown, Ellipsis, Pencil, Plus, Search, Trash2 } from '@lucide/vue'
import type * as Y from 'yjs'
import { computed, nextTick, ref, watch } from 'vue'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { addTab, removeTab, renameTab, type Tab } from './editor/tabs'
import { confirmDialog, promptDialog } from './ui/feedback'

const MAX_VISIBLE = 5

/** Tabs are pages of one note. Shown once a note has two; editors get a quiet "Add tab" before that. */
const props = defineProps<{ ydoc: Y.Doc; tabs: Tab[]; readOnly: boolean; mode?: 'default' | 'topbar' | 'add-only' }>()
const active = defineModel<string>({ required: true })
const label = (t: Tab, i: number) => t.title.trim() || (i === 0 ? 'Main' : 'Untitled')

const visibleTabs = computed(() => {
  const all = props.tabs.map((tab, index) => ({ tab, index }))
  if (all.length <= MAX_VISIBLE) return all
  const activeIdx = all.findIndex(({ tab }) => tab.id === active.value)
  if (activeIdx < MAX_VISIBLE) return all.slice(0, MAX_VISIBLE)
  return [...all.slice(0, MAX_VISIBLE - 1), all[activeIdx]]
})
const hiddenCount = computed(() => Math.max(0, props.tabs.length - visibleTabs.value.length))

const listOpen = ref(false)
const search = ref('')
const searchInput = ref<HTMLInputElement>()
const filteredTabs = computed(() => {
  const q = search.value.trim().toLowerCase()
  const all = props.tabs.map((tab, index) => ({ tab, index }))
  return q ? all.filter(({ tab, index }) => label(tab, index).toLowerCase().includes(q)) : all
})

watch(listOpen, (open) => {
  if (open) nextTick(() => searchInput.value?.focus())
  else search.value = ''
})

function select(id: string) {
  active.value = id
  listOpen.value = false
}
function pickFirst() {
  if (filteredTabs.value.length) select(filteredTabs.value[0].tab.id)
}

function add() {
  active.value = addTab(props.ydoc, `Tab ${props.tabs.length + 1}`)
}
async function rename(t: Tab, i: number) {
  if (props.readOnly) return
  const title = await promptDialog({ title: 'Rename tab', label: 'Name', value: label(t, i), confirmLabel: 'Rename' })
  if (title !== null) renameTab(props.ydoc, t.id, title.trim().slice(0, 80))
}
async function remove(t: Tab, i: number) {
  if (!(await confirmDialog({ title: `Delete the “${label(t, i)}” tab?`, body: "Everything on it is deleted for everyone. This can't be undone.", confirmLabel: 'Delete tab', danger: true }))) return
  removeTab(props.ydoc, t.id)
}
</script>

<template>
  <nav
    v-if="tabs.length > 1 && mode !== 'add-only'"
    :class="mode === 'topbar'
      ? 'flex min-w-0 max-w-full items-center gap-0.5 overflow-x-auto rounded-full border bg-background/85 p-0.5 backdrop-blur'
      : 'sticky top-0 z-20 mb-6 flex items-center gap-1 overflow-x-auto border-b bg-background/95 backdrop-blur'"
    aria-label="Note tabs"
  >
    <div role="tablist" class="flex items-center gap-0.5">
      <div v-for="{ tab: t, index: i } in visibleTabs" :key="t.id" class="group relative flex items-center">
        <button
          type="button" role="tab" :aria-selected="active === t.id" data-note-tab
          :class="[
            mode === 'topbar'
              ? 'max-w-36 truncate rounded-full px-2.5 py-1 text-xs transition-colors'
              : '-mb-px max-w-48 truncate border-b-2 px-3 py-2 text-sm transition-colors',
            mode === 'topbar'
              ? (active === t.id ? 'bg-accent font-medium text-foreground' : 'text-muted-foreground hover:text-foreground')
              : (active === t.id ? 'border-primary text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground'),
          ]"
          @click="active = t.id" @dblclick="rename(t, i)"
        >{{ label(t, i) }}</button>
        <DropdownMenu v-if="!readOnly && active === t.id" :modal="false">
          <DropdownMenuTrigger as-child>
            <Button variant="ghost" size="icon-sm" class="size-6 rounded-full text-muted-foreground" :aria-label="`${label(t, i)} tab options`"><Ellipsis /></Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start">
            <DropdownMenuItem @select="rename(t, i)"><Pencil />Rename</DropdownMenuItem>
            <DropdownMenuItem class="text-destructive" @select="remove(t, i)"><Trash2 />Delete tab</DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    </div>
    <Popover v-if="hiddenCount > 0" v-model:open="listOpen">
      <PopoverTrigger as-child>
        <Button
          variant="ghost"
          size="xs"
          :class="mode === 'topbar' ? 'h-6 rounded-full px-2 text-xs text-muted-foreground' : 'h-8 px-2 text-xs text-muted-foreground'"
          class="shrink-0 gap-0.5"
          :aria-label="`Show all ${tabs.length} tabs`"
          :title="`${hiddenCount} more tabs`"
        >
          +{{ hiddenCount }}<ChevronDown class="size-3" />
        </Button>
      </PopoverTrigger>
      <PopoverContent align="end" class="w-64 p-0">
        <div class="flex items-center gap-2 border-b px-2.5 py-2">
          <Search class="size-3.5 shrink-0 text-muted-foreground" />
          <input
            ref="searchInput"
            v-model="search"
            type="text"
            placeholder="Search tabs…"
            aria-label="Search tabs"
            class="w-full bg-transparent text-xs outline-none placeholder:text-muted-foreground"
            @keydown.enter.prevent="pickFirst"
          />
        </div>
        <div class="max-h-60 overflow-y-auto p-1">
          <button
            v-for="{ tab: t, index: i } in filteredTabs"
            :key="t.id"
            type="button"
            class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-xs transition-colors hover:bg-accent hover:text-accent-foreground"
            :class="active === t.id && 'bg-accent/60 font-medium text-foreground'"
            @click="select(t.id)"
          >
            <span class="min-w-0 flex-1 truncate">{{ label(t, i) }}</span>
            <Check v-if="active === t.id" class="size-3.5 shrink-0 text-primary" />
          </button>
          <p v-if="!filteredTabs.length" class="px-2 py-4 text-center text-xs text-muted-foreground">No matching tabs</p>
        </div>
      </PopoverContent>
    </Popover>
    <Button v-if="!readOnly" variant="ghost" size="icon-sm" :class="mode === 'topbar' && 'size-7 rounded-full'" class="shrink-0 text-muted-foreground" aria-label="Add tab" title="Add tab" @click="add"><Plus /></Button>
  </nav>
  <div v-else-if="tabs.length <= 1 && !readOnly && mode !== 'topbar'" class="-mt-8 mb-2 flex justify-end">
    <Button variant="ghost" size="sm" class="text-muted-foreground opacity-100 transition-opacity sm:opacity-0 sm:group-hover/note:opacity-100 focus-visible:opacity-100" @click="add"><Plus />Add tab</Button>
  </div>
</template>
