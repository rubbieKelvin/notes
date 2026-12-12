<script setup lang="ts">
import {
  BadgeCheck, BetweenHorizontalEnd, BetweenHorizontalStart, BetweenVerticalEnd, BetweenVerticalStart,
  Bookmark, Columns2, Lightbulb, Link2, PanelTop, Pencil, Play, Rows2, Scale, TableCellsMerge, TableCellsSplit, Trash2, Ungroup,
} from '@lucide/vue'
import type { Node as PMNode } from '@tiptap/pm/model'
import { NodeSelection } from '@tiptap/pm/state'
import type { Editor } from '@tiptap/vue-3'
import { onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { Button } from '@/components/ui/button'
import { Separator } from '@/components/ui/separator'
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from '@/components/ui/tooltip'
import { parseClip } from './Blocks'
import { deriveEmbed } from './links'
import { clipPrompt } from './SlashCommand'

/** Per-block actions for our note elements, pinned to the block the cursor is in. */
const props = defineProps<{ editor: Editor; column: HTMLElement }>()
const BLOCKS: Record<string, string> = { callout: 'Callout', aiSource: 'AI source', clip: 'Clip', runbook: 'Runbook', mermaid: 'Diagram', table: 'Table', linkCard: 'Link' }
const kinds = [
  { kind: 'hypothesis', label: 'Hypothesis', icon: Lightbulb },
  { kind: 'fact', label: 'Evidence', icon: BadgeCheck },
  { kind: 'contradicts', label: 'Contradicts', icon: Scale },
]
type TableAction = { label: string; icon: typeof PanelTop; danger?: boolean; can?: () => boolean; run: () => void }
const tableGroups: TableAction[][] = [
  [
    { label: 'Add column before', icon: BetweenVerticalStart, run: () => props.editor.chain().focus().addColumnBefore().run() },
    { label: 'Add column after', icon: BetweenVerticalEnd, run: () => props.editor.chain().focus().addColumnAfter().run() },
    { label: 'Delete column', icon: Columns2, danger: true, run: () => props.editor.chain().focus().deleteColumn().run() },
  ],
  [
    { label: 'Add row before', icon: BetweenHorizontalStart, run: () => props.editor.chain().focus().addRowBefore().run() },
    { label: 'Add row after', icon: BetweenHorizontalEnd, run: () => props.editor.chain().focus().addRowAfter().run() },
    { label: 'Delete row', icon: Rows2, danger: true, run: () => props.editor.chain().focus().deleteRow().run() },
  ],
  [
    { label: 'Toggle header row', icon: PanelTop, run: () => props.editor.chain().focus().toggleHeaderRow().run() },
    { label: 'Merge cells', icon: TableCellsMerge, can: () => props.editor.can().mergeCells(), run: () => props.editor.chain().focus().mergeCells().run() },
    { label: 'Split cell', icon: TableCellsSplit, can: () => props.editor.can().splitCell(), run: () => props.editor.chain().focus().splitCell().run() },
  ],
]

const block = shallowRef<{ node: PMNode; pos: number } | null>(null)
const top = ref(0)
const right = ref(0)

function update() {
  const { selection } = props.editor.state
  let found: { node: PMNode; pos: number } | null = null
  if (selection instanceof NodeSelection && BLOCKS[selection.node.type.name]) found = { node: selection.node, pos: selection.from }
  for (let d = selection.$from.depth; !found && d > 0; d--) {
    const node = selection.$from.node(d)
    if (BLOCKS[node.type.name]) found = { node, pos: selection.$from.before(d) }
  }
  const dom = found && (props.editor.view.nodeDOM(found.pos) as HTMLElement | null)
  if (!found || !dom || !props.editor.isFocused) return void (block.value = null)
  const box = props.column.getBoundingClientRect()
  const r = dom.getBoundingClientRect()
  // inside the block's top-right corner, so it never covers the block above (tables sit just above so header cells stay clear)
  top.value = r.top - box.top + (found.node.type.name === 'table' ? -34 : 6)
  right.value = Math.max(0, box.right - r.right + 6)
  block.value = found
}

// The toolbar's own buttons blur the editor for a moment; keep it open across that.
const onBlur = () => setTimeout(update)
onMounted(() => {
  props.editor.on('selectionUpdate', update).on('update', update).on('focus', update).on('blur', onBlur)
})
onBeforeUnmount(() => {
  props.editor.off('selectionUpdate', update).off('update', update).off('focus', update).off('blur', onBlur)
})

const run = (fn: () => void) => { fn(); props.editor.commands.focus() }
const setKind = (kind: string) => run(() => props.editor.view.dispatch(props.editor.state.tr.setNodeAttribute(block.value!.pos, 'kind', kind)))
const unwrap = () => {
  const { pos, node } = block.value!
  run(() => props.editor.view.dispatch(props.editor.state.tr.replaceWith(pos, pos + node.nodeSize, node.content)))
}
const remove = () => {
  const { pos, node } = block.value!
  run(() => props.editor.chain().deleteRange({ from: pos, to: pos + node.nodeSize }).run())
}
async function editClip() {
  const { pos, node } = block.value!
  const { url, start, end } = node.attrs
  const clip = parseClip((await clipPrompt(`${url} ${start}${end ? `-${end}` : ''}`)) ?? '')
  if (clip) props.editor.view.dispatch(props.editor.state.tr.setNodeMarkup(pos, undefined, { ...node.attrs, ...clip }))
  props.editor.commands.focus()
}
function setLinkMode(mode: 'bookmark' | 'embed') {
  const { pos } = block.value!
  run(() => props.editor.view.dispatch(props.editor.state.tr.setNodeAttribute(pos, 'mode', mode)))
}
function toPlainLink() {
  const { pos, node } = block.value!
  const url = String(node.attrs.url || '')
  const label = String(node.attrs.title || url)
  run(() => props.editor.chain().deleteRange({ from: pos, to: pos + node.nodeSize }).insertContentAt(pos, {
    type: 'paragraph',
    content: [{ type: 'text', text: label, marks: [{ type: 'link', attrs: { href: url } }] }],
  }).run())
}
</script>

<template>
  <TooltipProvider :delay-duration="300">
    <div
      v-if="block" role="toolbar" :aria-label="`${BLOCKS[block.node.type.name]} actions`"
      class="absolute z-30 flex max-w-full items-center gap-0.5 overflow-x-auto rounded-md border bg-background p-0.5"
      :style="{ top: `${top}px`, right: `${right}px` }"
      @mousedown.prevent
    >
      <template v-if="block.node.type.name === 'callout'">
        <Tooltip v-for="k in kinds" :key="k.kind">
          <TooltipTrigger as-child>
            <Button variant="ghost" size="icon-xs" :aria-label="k.label" :aria-pressed="block.node.attrs.kind === k.kind" :class="block.node.attrs.kind === k.kind && 'bg-accent'" @click="setKind(k.kind)"><component :is="k.icon" /></Button>
          </TooltipTrigger>
          <TooltipContent>{{ k.label }}</TooltipContent>
        </Tooltip>
        <Separator orientation="vertical" class="mx-0.5 h-4!" />
      </template>
      <template v-if="block.node.type.name === 'table'">
        <template v-for="(group, gi) in tableGroups" :key="gi">
          <Tooltip v-for="a in group" :key="a.label">
            <TooltipTrigger as-child>
              <Button variant="ghost" size="icon-xs" :aria-label="a.label" :disabled="a.can && !a.can()" :class="a.danger && 'hover:bg-destructive/10 hover:text-destructive'" @click="a.run"><component :is="a.icon" /></Button>
            </TooltipTrigger>
            <TooltipContent>{{ a.label }}</TooltipContent>
          </Tooltip>
          <Separator orientation="vertical" class="mx-0.5 h-4!" />
        </template>
      </template>
      <Tooltip v-if="block.node.type.name === 'callout' || block.node.type.name === 'aiSource'">
        <TooltipTrigger as-child><Button variant="ghost" size="icon-xs" aria-label="Unwrap" @click="unwrap"><Ungroup /></Button></TooltipTrigger>
        <TooltipContent>Unwrap, keep the text</TooltipContent>
      </Tooltip>
      <Tooltip v-if="block.node.type.name === 'clip'">
        <TooltipTrigger as-child><Button variant="ghost" size="icon-xs" aria-label="Edit clip" @click="editClip"><Pencil /></Button></TooltipTrigger>
        <TooltipContent>Edit link and time</TooltipContent>
      </Tooltip>
      <template v-if="block.node.type.name === 'linkCard'">
        <Tooltip>
          <TooltipTrigger as-child><Button variant="ghost" size="icon-xs" aria-label="Plain link" @click="toPlainLink"><Link2 /></Button></TooltipTrigger>
          <TooltipContent>Plain text link</TooltipContent>
        </Tooltip>
        <Tooltip>
          <TooltipTrigger as-child><Button variant="ghost" size="icon-xs" aria-label="Bookmark" :aria-pressed="block.node.attrs.mode !== 'embed'" :class="block.node.attrs.mode !== 'embed' && 'bg-accent'" @click="setLinkMode('bookmark')"><Bookmark /></Button></TooltipTrigger>
          <TooltipContent>Bookmark</TooltipContent>
        </Tooltip>
        <Tooltip v-if="deriveEmbed(block.node.attrs.url)">
          <TooltipTrigger as-child><Button variant="ghost" size="icon-xs" aria-label="Embed" :aria-pressed="block.node.attrs.mode === 'embed'" :class="block.node.attrs.mode === 'embed' && 'bg-accent'" @click="setLinkMode('embed')"><Play /></Button></TooltipTrigger>
          <TooltipContent>Embed</TooltipContent>
        </Tooltip>
        <Separator orientation="vertical" class="mx-0.5 h-4!" />
      </template>
      <Tooltip>
        <TooltipTrigger as-child><Button variant="ghost" size="icon-xs" class="hover:bg-destructive/10 hover:text-destructive" :aria-label="`Delete ${BLOCKS[block.node.type.name].toLowerCase()}`" @click="remove"><Trash2 /></Button></TooltipTrigger>
        <TooltipContent>Delete</TooltipContent>
      </Tooltip>
    </div>
  </TooltipProvider>
</template>
