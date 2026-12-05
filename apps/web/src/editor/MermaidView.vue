<script setup lang="ts">
import { Code, Maximize2, Minimize2, Workflow } from '@lucide/vue'
import { NodeViewContent, NodeViewWrapper, nodeViewProps } from '@tiptap/vue-3'
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { Button } from '@/components/ui/button'
import { useTheme } from '../theme'

const props = defineProps(nodeViewProps)
const { isDark } = useTheme()
const editable = computed(() => props.editor.isEditable)
const source = computed(() => props.node.textContent)
// a new (empty) diagram opens on its source; others open on the picture
const showCode = ref(!source.value.trim())
const expanded = ref(false)
const svg = ref('')
const error = ref('')

function onKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    e.preventDefault()
    setExpanded(false)
  }
}

function setExpanded(v: boolean) {
  expanded.value = v
  document.body.style.overflow = v ? 'hidden' : ''
  window.removeEventListener('keydown', onKeydown)
  if (v) window.addEventListener('keydown', onKeydown)
}

onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
  if (expanded.value) document.body.style.overflow = ''
})

let seq = 0
let timer: ReturnType<typeof setTimeout> | undefined
watch([source, isDark], ([text, dark]) => {
  clearTimeout(timer)
  timer = setTimeout(async () => {
    if (!text.trim()) return void ([svg.value, error.value] = ['', ''])
    const { default: mermaid } = await import('mermaid') // large; only notes with diagrams pay for it
    mermaid.initialize({ startOnLoad: false, securityLevel: 'strict', suppressErrorRendering: true, theme: dark ? 'dark' : 'neutral' })
    const mine = ++seq
    try {
      const out = await mermaid.render(`mermaid-${crypto.randomUUID()}`, text)
      if (mine === seq) [svg.value, error.value] = [out.svg, '']
    } catch (e) {
      if (mine === seq) error.value = e instanceof Error ? e.message : String(e)
    }
  }, 300)
}, { immediate: true })
</script>

<template>
  <NodeViewWrapper
    class="not-prose overflow-hidden bg-background"
    :class="expanded ? 'fixed inset-0 z-50 m-0 flex flex-col rounded-none border-0' : 'my-4 rounded-lg border'"
    data-type="mermaid"
  >
    <div contenteditable="false" class="flex h-9 shrink-0 items-center gap-1.5 border-b px-3 text-xs font-medium text-muted-foreground select-none">
      <Workflow class="size-3.5" />Diagram
      <div class="ml-auto flex items-center gap-1">
        <Button v-if="editable" variant="ghost" size="xs" class="gap-1.5" :aria-pressed="showCode" @click="showCode = !showCode">
          <Code class="size-3.5" />{{ showCode ? 'Hide code' : 'Edit code' }}
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          :aria-label="expanded ? 'Exit fullscreen' : 'Fullscreen'"
          :title="expanded ? 'Exit fullscreen (Esc)' : 'Fullscreen'"
          @click="setExpanded(!expanded)"
        >
          <Minimize2 v-if="expanded" class="size-3.5" />
          <Maximize2 v-else class="size-3.5" />
        </Button>
      </div>
    </div>
    <pre
      v-show="editable && showCode"
      class="m-0! rounded-none! border-0! border-b! bg-muted/50! px-4 py-3 font-mono text-[13px] leading-relaxed whitespace-pre-wrap text-foreground"
      :class="expanded && 'max-h-[35vh] shrink-0 overflow-auto'"
    ><NodeViewContent as="code" /></pre>
    <div contenteditable="false" :class="expanded ? 'min-h-0 flex-1 overflow-auto p-6' : 'px-4 py-3'">
      <p v-if="error" class="font-mono text-xs whitespace-pre-wrap text-destructive">{{ error }}</p>
      <!-- mermaid's strict mode sanitizes the SVG it returns -->
      <div
        v-else-if="svg"
        :class="expanded ? 'flex h-full w-full items-center justify-center [&_svg]:h-full [&_svg]:w-full [&_svg]:max-w-none!' : 'flex justify-center [&_svg]:max-w-full'"
        v-html="svg"
      />
      <p v-else class="text-xs text-muted-foreground">{{ editable ? 'Write mermaid code above, e.g. graph TD; A-->B' : 'Empty diagram' }}</p>
    </div>
  </NodeViewWrapper>
</template>
