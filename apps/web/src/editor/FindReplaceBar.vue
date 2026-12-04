<script setup lang="ts">
import type { Editor } from '@tiptap/core'
import { ChevronDown, ChevronRight, ChevronUp, CaseSensitive, WholeWord, X } from '@lucide/vue'
import { nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { searchPluginKey } from './SearchAndReplace'

const props = defineProps<{ editor: Editor; readOnly?: boolean }>()

const visible = ref(false)
const showReplace = ref(false)
const query = ref('')
const replacement = ref('')
const caseSensitive = ref(false)
const wholeWord = ref(false)
const matchCount = ref(0)
const activeIndex = ref(0)
const findInput = ref<{ $el?: HTMLElement } | null>(null)

function sync() {
  const s = searchPluginKey.getState(props.editor.state)
  matchCount.value = s?.matches.length ?? 0
  activeIndex.value = s?.index ?? 0
}

watch(
  () => props.editor,
  (ed, prev) => {
    prev?.off('transaction', sync)
    ed.on('transaction', sync)
    sync()
  },
  { immediate: true },
)

onBeforeUnmount(() => {
  props.editor.off('transaction', sync)
})

watch(query, (q) => {
  if (visible.value) props.editor.commands.setSearchTerm(q)
})

function toggleCase() {
  caseSensitive.value = !caseSensitive.value
  props.editor.commands.setSearchOptions({ caseSensitive: caseSensitive.value })
}

function toggleWholeWord() {
  wholeWord.value = !wholeWord.value
  props.editor.commands.setSearchOptions({ wholeWord: wholeWord.value })
}

function focusInput() {
  nextTick(() => {
    const el = findInput.value?.$el
    const input = el instanceof HTMLInputElement ? el : el?.querySelector('input')
    input?.focus()
    input?.select()
  })
}

function open(opts: { replace?: boolean } = {}) {
  const { from, to } = props.editor.state.selection
  if (from !== to) {
    const selected = props.editor.state.doc.textBetween(from, to, ' ')
    if (selected && !selected.includes('\n') && selected.length <= 120) query.value = selected
  }
  visible.value = true
  if (opts.replace && !props.readOnly) showReplace.value = true
  props.editor.commands.setSearchTerm(query.value)
  focusInput()
}

function close() {
  visible.value = false
  props.editor.commands.clearSearch()
  props.editor.view.dom.focus({ preventScroll: true })
}

function onFindKey(e: KeyboardEvent) {
  if (e.key === 'Enter') {
    e.preventDefault()
    if (e.shiftKey) props.editor.commands.prevSearchMatch()
    else props.editor.commands.nextSearchMatch()
  }
}

defineExpose({ open, close, visible })
</script>

<template>
  <aside
    v-if="visible"
    role="search"
    aria-label="Find and replace"
    class="fixed top-14 right-4 z-30 grid w-[min(22rem,calc(100vw-2rem))] gap-1.5 rounded-lg border bg-popover p-2 text-popover-foreground"
    @keydown.escape.stop.prevent="close"
  >
    <div class="flex items-center gap-1">
      <Button
        v-if="!readOnly"
        variant="ghost" size="icon-xs"
        :aria-label="showReplace ? 'Hide replace' : 'Show replace'"
        :aria-expanded="showReplace"
        @click="showReplace = !showReplace"
      >
        <ChevronRight class="size-3.5 transition-transform" :class="showReplace && 'rotate-90'" />
      </Button>

      <div class="relative min-w-0 flex-1">
        <Input
          ref="findInput"
          v-model="query"
          placeholder="Find in note…"
          aria-label="Find in note"
          class="h-7 pr-14 text-xs"
          @keydown="onFindKey"
        />
        <span
          v-if="query"
          class="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 text-[11px] tabular-nums text-muted-foreground"
          aria-live="polite"
        >
          {{ matchCount ? `${activeIndex + 1}/${matchCount}` : '0' }}
        </span>
      </div>

      <Button
        variant="ghost" size="icon-xs" title="Match case" aria-label="Match case"
        :aria-pressed="caseSensitive" :class="caseSensitive && 'bg-accent text-foreground'"
        @click="toggleCase"
      ><CaseSensitive class="size-3.5" /></Button>
      <Button
        variant="ghost" size="icon-xs" title="Whole word" aria-label="Whole word"
        :aria-pressed="wholeWord" :class="wholeWord && 'bg-accent text-foreground'"
        @click="toggleWholeWord"
      ><WholeWord class="size-3.5" /></Button>
      <Button
        variant="ghost" size="icon-xs" title="Previous match (Shift+Enter)" aria-label="Previous match"
        :disabled="!matchCount" @click="editor.commands.prevSearchMatch()"
      ><ChevronUp class="size-3.5" /></Button>
      <Button
        variant="ghost" size="icon-xs" title="Next match (Enter)" aria-label="Next match"
        :disabled="!matchCount" @click="editor.commands.nextSearchMatch()"
      ><ChevronDown class="size-3.5" /></Button>
      <Button
        variant="ghost" size="icon-xs" title="Close (Esc)" aria-label="Close find"
        @click="close"
      ><X class="size-3.5" /></Button>
    </div>

    <div v-if="showReplace && !readOnly" class="flex items-center gap-1 pl-7">
      <Input
        v-model="replacement"
        placeholder="Replace with…"
        aria-label="Replace with"
        class="h-7 min-w-0 flex-1 text-xs"
        @keydown.enter.prevent="editor.commands.replaceCurrentMatch(replacement)"
      />
      <Button
        variant="outline" size="xs" class="h-7 px-2 text-xs"
        :disabled="!matchCount" @click="editor.commands.replaceCurrentMatch(replacement)"
      >Replace</Button>
      <Button
        variant="outline" size="xs" class="h-7 px-2 text-xs"
        :disabled="!matchCount" @click="editor.commands.replaceAllMatches(replacement)"
      >All</Button>
    </div>
  </aside>
</template>
