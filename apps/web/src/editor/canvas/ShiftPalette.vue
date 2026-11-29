<script setup lang="ts">
import { ArrowUpRight, Circle, Eraser, MousePointer2, PaintBucket, Pencil, Square, Type } from '@lucide/vue'
import { Button } from '@/components/ui/button'
import { COLORS, FONT_FAMILIES, SIZE_BANDS, TEXT_SIZES, sizeLabel, type FontFamily, type Tool } from './types'

defineProps<{
  x: number
  y: number
  tool: Tool
  style: { color: string; size: number; fill: boolean; fontFamily: FontFamily; fontSize: number }
}>()
const emit = defineEmits<{
  tool: [Tool]
  color: [string]
  size: [number]
  fill: [boolean]
  fontFamily: [FontFamily]
  fontSize: [number]
}>()

const TOOLS = [
  { id: 'select', icon: MousePointer2, label: 'Select' },
  { id: 'draw', icon: Pencil, label: 'Pen' },
  { id: 'eraser', icon: Eraser, label: 'Eraser' },
  { id: 'rect', icon: Square, label: 'Rectangle' },
  { id: 'ellipse', icon: Circle, label: 'Ellipse' },
  { id: 'arrow', icon: ArrowUpRight, label: 'Arrow' },
  { id: 'text', icon: Type, label: 'Text' },
] as const
</script>

<template>
  <div
    data-chrome role="dialog" aria-label="Quick style palette"
    class="absolute z-[1000] w-60 rounded-xl border bg-popover/95 p-2.5 text-popover-foreground shadow-lg backdrop-blur select-none"
    :style="{ left: `${x}px`, top: `${y}px` }"
    @mousedown.prevent
  >
    <div class="mb-2 flex items-center justify-between gap-0.5">
      <Button
        v-for="t in TOOLS" :key="t.id" variant="ghost" size="icon-xs"
        :aria-label="t.label" :title="t.label" :aria-pressed="tool === t.id"
        :class="tool === t.id && 'bg-accent text-accent-foreground'"
        @click="emit('tool', t.id)"
      ><component :is="t.icon" /></Button>
    </div>

    <div class="mb-2 flex items-center justify-between gap-1 border-t pt-2">
      <button
        v-for="c in COLORS" :key="c.value" type="button"
        :aria-label="c.label" :title="c.label" :aria-pressed="style.color === c.value"
        class="size-5 rounded-full ring-offset-2 ring-offset-popover transition-transform hover:scale-110"
        :class="style.color === c.value && 'ring-2 ring-ring'"
        :style="{ background: c.value }"
        @click="emit('color', c.value)"
      />
      <Button
        variant="ghost" size="icon-xs" aria-label="Fill shapes" title="Fill shapes"
        :aria-pressed="style.fill" :class="style.fill && 'bg-accent text-accent-foreground'"
        @click="emit('fill', !style.fill)"
      ><PaintBucket /></Button>
    </div>

    <div class="grid grid-cols-3 gap-1 border-t pt-2">
      <button
        v-for="b in SIZE_BANDS" :key="b.label" type="button"
        :aria-pressed="sizeLabel(style.size) === b.label"
        class="rounded-md border px-2 py-1 text-[11px] hover:bg-accent"
        :class="sizeLabel(style.size) === b.label ? 'border-ring bg-accent font-medium text-accent-foreground' : 'border-transparent text-muted-foreground'"
        @click="emit('size', Math.round((b.from + b.to) / 2))"
      >{{ b.label }}</button>
    </div>

    <div class="mt-1.5 flex items-center justify-between gap-1 border-t pt-1.5">
      <div class="flex gap-0.5">
        <button
          v-for="f in FONT_FAMILIES" :key="f.value" type="button"
          :aria-pressed="style.fontFamily === f.value"
          class="rounded px-1.5 py-0.5 text-[11px] hover:bg-accent"
          :class="style.fontFamily === f.value ? 'bg-accent font-medium text-accent-foreground' : 'text-muted-foreground'"
          :style="{ fontFamily: f.css }"
          @click="emit('fontFamily', f.value)"
        >{{ f.label }}</button>
      </div>
      <div class="flex gap-0.5">
        <button
          v-for="sz in TEXT_SIZES" :key="sz.label" type="button"
          :aria-pressed="style.fontSize === sz.px"
          class="rounded px-1.5 py-0.5 text-[11px] hover:bg-accent"
          :class="style.fontSize === sz.px ? 'bg-accent font-medium text-accent-foreground' : 'text-muted-foreground'"
          @click="emit('fontSize', sz.px)"
        >{{ sz.label }}</button>
      </div>
    </div>
  </div>
</template>
