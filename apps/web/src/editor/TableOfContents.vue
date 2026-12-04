<script setup lang="ts">
import type { Editor } from '@tiptap/core'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { extractHeadings, type TocHeading } from './toc'

const props = defineProps<{ editor: Editor }>()

const headings = ref<TocHeading[]>([])
const activeId = ref<string>('')

const minLevel = computed(() => headings.value.reduce((m, h) => Math.min(m, h.level), 6))

function refresh() {
  headings.value = extractHeadings(props.editor.state.doc)
  updateActive()
}

let raf = 0
function scheduleActive() {
  if (raf) return
  raf = requestAnimationFrame(() => {
    raf = 0
    updateActive()
  })
}

function updateActive() {
  const list = headings.value
  if (!list.length) {
    activeId.value = ''
    return
  }
  let current = list[0].id
  for (const h of list) {
    try {
      const dom = props.editor.view.nodeDOM(h.pos) as HTMLElement | null
      if (!dom) continue
      if (dom.getBoundingClientRect().top <= 140) current = h.id
      else break
    } catch {
      // Ignore unmounted positions during editor swap
    }
  }
  activeId.value = current
}

function jumpTo(h: TocHeading) {
  activeId.value = h.id
  try {
    const dom = props.editor.view.nodeDOM(h.pos) as HTMLElement | null
    if (!dom) return
    const y = dom.getBoundingClientRect().top + window.scrollY - 84
    window.scrollTo({ top: Math.max(0, y), behavior: 'smooth' })
  } catch {
    // Ignore if node was removed
  }
}

watch(
  () => props.editor,
  (ed, prev) => {
    prev?.off('update', refresh)
    ed.on('update', refresh)
    refresh()
  },
  { immediate: true },
)

onMounted(() => window.addEventListener('scroll', scheduleActive, { passive: true }))
onBeforeUnmount(() => {
  if (raf) cancelAnimationFrame(raf)
  window.removeEventListener('scroll', scheduleActive)
  props.editor.off('update', refresh)
})
</script>

<template>
  <aside
    v-if="headings.length"
    class="pointer-events-none absolute inset-y-0 right-full mr-8 hidden w-56 xl:block"
    aria-label="Table of contents"
  >
    <nav class="pointer-events-auto sticky top-24 max-h-[calc(100vh-8rem)] overflow-y-auto pr-2">
      <p class="mb-2 pl-2.5 text-[11px] font-medium tracking-wide text-muted-foreground/70 uppercase">On this page</p>
      <ul class="grid gap-0.5 border-l border-border/70">
        <li v-for="h in headings" :key="h.id">
          <button
            type="button"
            class="-ml-px block w-full truncate border-l-2 py-1 pr-2 text-left text-xs transition-colors"
            :style="{ paddingLeft: `${0.625 + (h.level - minLevel) * 0.65}rem` }"
            :class="activeId === h.id
              ? 'border-primary font-medium text-foreground'
              : 'border-transparent text-muted-foreground hover:text-foreground'"
            :title="h.text"
            @click="jumpTo(h)"
          >
            {{ h.text }}
          </button>
        </li>
      </ul>
    </nav>
  </aside>
</template>
