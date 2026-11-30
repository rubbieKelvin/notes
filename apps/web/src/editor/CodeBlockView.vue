<script setup lang="ts">
import { Check, ChevronDown, Code2, Copy } from '@lucide/vue'
import { NodeViewContent, NodeViewWrapper, nodeViewProps } from '@tiptap/vue-3'
import { computed, ref } from 'vue'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'

const props = defineProps(nodeViewProps)

const LABELS: Record<string, string> = {
  '': 'Plain text',
  plaintext: 'Plain text',
  bash: 'Bash',
  c: 'C',
  cpp: 'C++',
  csharp: 'C#',
  css: 'CSS',
  diff: 'Diff',
  go: 'Go',
  graphql: 'GraphQL',
  ini: 'INI',
  java: 'Java',
  javascript: 'JavaScript',
  json: 'JSON',
  kotlin: 'Kotlin',
  less: 'Less',
  lua: 'Lua',
  makefile: 'Makefile',
  markdown: 'Markdown',
  objectivec: 'Objective-C',
  perl: 'Perl',
  php: 'PHP',
  python: 'Python',
  r: 'R',
  ruby: 'Ruby',
  rust: 'Rust',
  scss: 'SCSS',
  shell: 'Shell',
  sql: 'SQL',
  swift: 'Swift',
  typescript: 'TypeScript',
  vbnet: 'VB.NET',
  wasm: 'WebAssembly',
  xml: 'HTML / XML',
  yaml: 'YAML',
}

const languages = computed(() => {
  const raw: string[] = props.extension.options.lowlight?.listLanguages?.() ?? Object.keys(LABELS).filter(Boolean)
  const items = raw
    .filter((l) => l !== 'plaintext')
    .map((id) => ({ id, label: LABELS[id] ?? id }))
    .sort((a, b) => a.label.localeCompare(b.label))
  return [{ id: '', label: 'Plain text' }, ...items]
})

const current = computed(() => {
  const lang = String(props.node.attrs.language ?? '')
  return LABELS[lang] ?? (lang || 'Plain text')
})
const editable = computed(() => props.editor.isEditable)

const copied = ref(false)
async function copy() {
  await navigator.clipboard.writeText(props.node.textContent)
  copied.value = true
  setTimeout(() => (copied.value = false), 1500)
}
</script>

<template>
  <NodeViewWrapper class="not-prose my-4 overflow-hidden rounded-lg border bg-stone-50/60" data-type="code-block">
    <div contenteditable="false" class="flex h-9 items-center justify-between gap-1 border-b px-1.5 text-xs select-none">
      <DropdownMenu :modal="false">
        <DropdownMenuTrigger as-child :disabled="!editable">
          <Button variant="ghost" size="xs" class="gap-1.5 font-medium text-muted-foreground" aria-label="Code language">
            <Code2 class="size-3.5" />{{ current }}<ChevronDown v-if="editable" class="size-3 opacity-60" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start" class="max-h-64 overflow-y-auto">
          <DropdownMenuItem
            v-for="lang in languages" :key="lang.id"
            :class="(node.attrs.language || '') === lang.id && 'bg-accent font-medium'"
            @select="updateAttributes({ language: lang.id || null })"
          >{{ lang.label }}</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>

      <Button variant="ghost" size="icon-sm" class="size-7 text-muted-foreground" :aria-label="copied ? 'Copied' : 'Copy code'" :title="copied ? 'Copied' : 'Copy'" @click="copy">
        <component :is="copied ? Check : Copy" class="size-3.5" />
      </Button>
    </div>
    <pre class="m-0! rounded-none! border-0! bg-transparent! px-4 py-3 font-mono text-[13px] leading-relaxed text-stone-800"><NodeViewContent as="code" :class="node.attrs.language ? `language-${node.attrs.language}` : undefined" /></pre>
  </NodeViewWrapper>
</template>
