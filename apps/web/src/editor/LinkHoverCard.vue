<script setup lang="ts">
import { Bookmark, ExternalLink, Globe, Play } from '@lucide/vue'
import type { Editor } from '@tiptap/core'
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from 'vue'
import { Button } from '@/components/ui/button'
import { deriveEmbed, fetchLinkPreview, linkHost, type LinkPreview } from './links'

const props = defineProps<{ editor: Editor; column: HTMLElement; readOnly?: boolean }>()

const active = shallowRef<{ el: HTMLAnchorElement; preview: LinkPreview } | null>(null)
const top = ref(0)
const left = ref(0)
const iconBroken = ref(false)
const imageBroken = ref(false)

let hideTimer: ReturnType<typeof setTimeout> | undefined
let currentEl: HTMLAnchorElement | null = null

const embed = computed(() => (active.value ? deriveEmbed(active.value.preview.url) : null))

function clearHide() {
  clearTimeout(hideTimer)
  hideTimer = undefined
}

function scheduleHide() {
  clearHide()
  hideTimer = setTimeout(() => {
    currentEl = null
    active.value = null
  }, 180)
}

function positionCard(el: HTMLElement) {
  const box = props.column.getBoundingClientRect()
  const r = el.getBoundingClientRect()
  const cardW = Math.min(288, box.width)
  left.value = Math.max(0, Math.min(r.left - box.left, box.width - cardW))
  top.value = r.bottom - box.top + 8
}

async function onMouseOver(e: MouseEvent) {
  const a = (e.target as HTMLElement | null)?.closest('a[href]') as HTMLAnchorElement | null
  if (!a || a.classList.contains('note-ref') || a.closest('[data-type="link-card"], [data-type="clip"]')) return
  const href = a.getAttribute('href') ?? ''
  if (!/^https?:\/\//i.test(href)) return

  clearHide()
  if (currentEl === a && active.value) return
  currentEl = a
  const preview = await fetchLinkPreview(href)
  if (currentEl !== a || !preview || !preview.title || !preview.image) return
  iconBroken.value = false
  imageBroken.value = false
  positionCard(a)
  active.value = { el: a, preview }
}

function onMouseOut(e: MouseEvent) {
  const a = (e.target as HTMLElement | null)?.closest('a[href]')
  if (!a || a !== currentEl) return
  if ((e.relatedTarget as HTMLElement | null)?.closest('[data-link-hover-card]')) return
  scheduleHide()
}

function convertTo(mode: 'bookmark' | 'embed') {
  if (!active.value || props.readOnly) return
  const { el, preview } = active.value
  const pos = props.editor.view.posAtDOM(el, 0)
  const $pos = props.editor.state.doc.resolve(pos)
  // Replace the enclosing paragraph if the link is its only content, otherwise insert below it.
  const parent = $pos.parent
  const attrs = {
    url: preview.url,
    mode,
    title: preview.title,
    description: preview.description,
    image: preview.image,
    siteName: preview.siteName,
    icon: preview.icon,
  }
  const chain = props.editor.chain().focus()
  if ($pos.depth >= 1 && parent.type.name === 'paragraph' && parent.textContent.trim() === el.textContent?.trim()) {
    chain.deleteRange({ from: $pos.before(1), to: $pos.after(1) }).insertContentAt($pos.before(1), { type: 'linkCard', attrs }).run()
  } else {
    chain.insertContentAt($pos.after(1), { type: 'linkCard', attrs }).run()
  }
  active.value = null
  currentEl = null
}

onMounted(() => {
  const dom = props.editor.view.dom
  dom.addEventListener('mouseover', onMouseOver)
  dom.addEventListener('mouseout', onMouseOut)
})
onBeforeUnmount(() => {
  clearHide()
  const dom = props.editor.view.dom
  dom.removeEventListener('mouseover', onMouseOver)
  dom.removeEventListener('mouseout', onMouseOut)
})
</script>

<template>
  <div
    v-if="active && !imageBroken"
    data-link-hover-card
    role="dialog"
    aria-label="Link preview"
    class="absolute z-40 w-[min(18rem,100%)] overflow-hidden rounded-lg border bg-popover text-popover-foreground shadow-lg"
    :style="{ top: `${top}px`, left: `${left}px` }"
    @mouseenter="clearHide"
    @mouseleave="scheduleHide"
    @mousedown.prevent
  >
    <img :src="active.preview.image" alt="" class="h-36 w-full border-b object-cover" @error="imageBroken = true" />
    <div class="space-y-1.5 p-3">
      <p class="line-clamp-2 text-sm font-medium leading-snug">{{ active.preview.title }}</p>
      <p v-if="active.preview.description" class="line-clamp-2 text-xs text-muted-foreground">{{ active.preview.description }}</p>
      <div class="flex items-center justify-between gap-2 pt-1 text-[11px] text-muted-foreground">
        <span class="flex min-w-0 items-center gap-1.5">
          <img
            v-if="active.preview.icon && !iconBroken" :src="active.preview.icon" alt=""
            class="size-3.5 shrink-0 rounded-xs object-contain" @error="iconBroken = true"
          />
          <Globe v-else class="size-3.5 shrink-0" />
          <span class="truncate">{{ active.preview.siteName || linkHost(active.preview.url) }}</span>
        </span>
        <a :href="active.preview.url" target="_blank" rel="noopener noreferrer" class="inline-flex shrink-0 items-center gap-1 hover:text-foreground">
          Open <ExternalLink class="size-3" />
        </a>
      </div>
      <div v-if="!readOnly" class="flex items-center gap-1 border-t pt-2">
        <Button variant="ghost" size="xs" class="h-6 px-2 text-xs" @click="convertTo('bookmark')"><Bookmark class="size-3" />Bookmark</Button>
        <Button v-if="embed" variant="ghost" size="xs" class="h-6 px-2 text-xs" @click="convertTo('embed')"><Play class="size-3" />Embed</Button>
      </div>
    </div>
  </div>
</template>
