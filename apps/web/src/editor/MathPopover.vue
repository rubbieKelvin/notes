<script setup lang="ts">
import type { Editor } from '@tiptap/core'
import { Check, Sigma, Trash2, X } from '@lucide/vue'
import katex from 'katex'
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { Button } from '@/components/ui/button'
import { Textarea } from '@/components/ui/textarea'
import { activeMathPopover, closeMathPopover } from './mathPopover'

const props = defineProps<{ editor: Editor; column: HTMLElement }>()

const req = computed(() => (activeMathPopover.value?.editor === props.editor ? activeMathPopover.value : null))
const latex = ref('')
const top = ref(0)
const left = ref(0)
const card = ref<HTMLElement>()
const inputWrap = ref<{ $el?: HTMLElement } | null>(null)

const previewHtml = computed(() => {
  if (!req.value || !latex.value.trim()) return ''
  return katex.renderToString(latex.value, {
    throwOnError: false,
    displayMode: req.value.kind === 'block',
  })
})

function updatePosition() {
  const r = req.value
  if (!r) return
  const box = props.column.getBoundingClientRect()
  const dom = r.pos !== undefined ? (props.editor.view.nodeDOM(r.pos) as HTMLElement | null) : null
  const rect = dom?.getBoundingClientRect() ?? (() => {
    const c = props.editor.view.coordsAtPos(r.anchorPos)
    return { left: c.left, top: c.top, bottom: c.bottom }
  })()
  const width = Math.min(352, box.width)
  left.value = Math.max(0, Math.min(rect.left - box.left, box.width - width))
  top.value = rect.bottom - box.top + 8
}

function focusInput() {
  nextTick(() => {
    const el = inputWrap.value?.$el
    const textarea = el instanceof HTMLTextAreaElement ? el : el?.querySelector('textarea')
    if (!textarea) return
    textarea.focus({ preventScroll: true })
    textarea.select()
  })
}

watch(req, (next) => {
  if (!next) return
  latex.value = next.initialLatex
  updatePosition()
  focusInput()
})

function close(restoreFocus = true) {
  closeMathPopover()
  if (restoreFocus) props.editor.view.dom.focus({ preventScroll: true })
}

function submit() {
  const r = req.value
  const value = latex.value.trim()
  if (!r || !value) return
  const ed = props.editor
  if (r.pos !== undefined) {
    const chain = ed.chain().setNodeSelection(r.pos)
    ;(r.kind === 'inline' ? chain.updateInlineMath({ latex: value }) : chain.updateBlockMath({ latex: value })).run()
  } else if (r.kind === 'inline') {
    ed.chain().setTextSelection(r.anchorPos).insertInlineMath({ latex: value }).run()
  } else {
    if (ed.chain().setTextSelection(r.anchorPos).insertBlockMath({ latex: value }).run()) {
      ed.commands.setTextSelection(ed.state.selection.to + 1)
    }
  }
  close(true)
}

function remove() {
  const r = req.value
  if (!r || r.pos === undefined) return
  const ed = props.editor
  const chain = ed.chain().setNodeSelection(r.pos)
  ;(r.kind === 'inline' ? chain.deleteInlineMath() : chain.deleteBlockMath()).run()
  close(true)
}

function onKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    e.preventDefault()
    e.stopPropagation()
    close(true)
    return
  }
  if (e.key === 'Enter') {
    const isInlineSubmit = req.value?.kind === 'inline' && !e.shiftKey && !e.metaKey && !e.ctrlKey
    const isModSubmit = e.metaKey || e.ctrlKey
    if (isInlineSubmit || isModSubmit) {
      e.preventDefault()
      submit()
    }
  }
}

function onOutsideMouseDown(e: MouseEvent) {
  if (!req.value) return
  if (card.value?.contains(e.target as Node)) return
  close(false)
}

window.addEventListener('mousedown', onOutsideMouseDown)
onBeforeUnmount(() => {
  window.removeEventListener('mousedown', onOutsideMouseDown)
  if (req.value) closeMathPopover()
})
</script>

<template>
  <div
    v-if="req"
    ref="card"
    role="dialog"
    :aria-label="req.kind === 'block' ? 'Edit block equation' : 'Edit inline equation'"
    class="absolute z-30 grid w-[min(22rem,100%)] gap-2 rounded-lg border bg-popover p-2.5 text-popover-foreground"
    :style="{ top: `${top}px`, left: `${left}px` }"
  >
    <div class="flex items-center justify-between text-xs text-muted-foreground">
      <span class="flex items-center gap-1.5 font-medium">
        <Sigma class="size-3.5" />
        {{ req.kind === 'block' ? 'Block equation' : 'Inline equation' }}
      </span>
      <div class="flex items-center gap-0.5">
        <Button
          v-if="req.pos !== undefined"
          type="button" variant="ghost" size="icon-xs"
          class="text-muted-foreground hover:text-destructive"
          aria-label="Delete equation" title="Delete equation"
          @click="remove"
        ><Trash2 class="size-3.5" /></Button>
        <Button
          type="button" variant="ghost" size="icon-xs"
          class="text-muted-foreground"
          aria-label="Close" title="Close (Esc)"
          @click="close(true)"
        ><X class="size-3.5" /></Button>
      </div>
    </div>

    <Textarea
      ref="inputWrap"
      v-model="latex"
      :rows="req.kind === 'block' ? 3 : 2"
      placeholder="E = mc^2"
      aria-label="LaTeX"
      class="min-h-0 resize-none font-mono text-xs"
      @keydown="onKeydown"
    />

    <!-- eslint-disable-next-line vue/no-v-html -- preview HTML is produced by KaTeX with default trust: false -->
    <div v-if="previewHtml" class="max-h-36 overflow-x-auto overflow-y-auto rounded-md border bg-muted/50 px-2.5 py-2 text-sm" v-html="previewHtml" />

    <div class="flex items-center justify-between gap-2">
      <span class="text-[11px] text-muted-foreground">{{ req.kind === 'block' ? '⌘↵ to save' : '↵ to save · ⇧↵ newline' }}</span>
      <Button type="button" size="xs" class="gap-1" :disabled="!latex.trim()" @click="submit">
        <Check class="size-3.5" />{{ req.pos !== undefined ? 'Save' : 'Insert' }}
      </Button>
    </div>
  </div>
</template>
