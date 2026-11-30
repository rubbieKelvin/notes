<script setup lang="ts">
import { ExternalLink, Globe } from '@lucide/vue'
import { NodeViewWrapper, nodeViewProps } from '@tiptap/vue-3'
import { computed, onMounted, ref } from 'vue'
import { deriveEmbed, fetchLinkPreview, linkHost } from './links'

const props = defineProps(nodeViewProps)
const iconBroken = ref(false)
const imageBroken = ref(false)

const url = computed(() => String(props.node.attrs.url || ''))
const embed = computed(() => deriveEmbed(url.value))
const showEmbed = computed(() => props.node.attrs.mode === 'embed' && !!embed.value)
const host = computed(() => props.node.attrs.siteName || linkHost(url.value))

onMounted(async () => {
  if (!props.editor.isEditable || !url.value || props.node.attrs.title) return
  const p = await fetchLinkPreview(url.value)
  if (!p) return
  props.updateAttributes({
    title: p.title || linkHost(url.value),
    description: p.description,
    image: p.image,
    siteName: p.siteName,
    icon: p.icon,
  })
})
</script>

<template>
  <NodeViewWrapper class="my-2.5" data-type="link-card" :data-mode="showEmbed ? 'embed' : 'bookmark'">
    <div v-if="showEmbed && embed" contenteditable="false" class="overflow-hidden rounded-lg border bg-card">
      <iframe
        v-if="embed.aspect"
        :src="embed.embedUrl"
        :title="node.attrs.title || embed.provider"
        :style="{ height: embed.aspect }"
        class="w-full border-0"
        sandbox="allow-scripts allow-same-origin allow-presentation allow-popups"
        loading="lazy"
        allowfullscreen
      />
      <div v-else class="aspect-video w-full bg-stone-100">
        <iframe
          :src="embed.embedUrl"
          :title="node.attrs.title || embed.provider"
          class="h-full w-full border-0"
          sandbox="allow-scripts allow-same-origin allow-presentation allow-popups"
          loading="lazy"
          allowfullscreen
        />
      </div>
      <a
        :href="url" target="_blank" rel="noopener noreferrer"
        class="flex items-center justify-between gap-2 border-t px-3 py-1.5 text-xs text-muted-foreground no-underline hover:bg-accent/50 hover:text-foreground"
      >
        <span class="truncate">{{ embed.provider }} · {{ node.attrs.title || url }}</span>
        <ExternalLink class="size-3.5 shrink-0" />
      </a>
    </div>

    <a
      v-else
      contenteditable="false"
      :href="url" target="_blank" rel="noopener noreferrer"
      class="not-prose group flex items-stretch justify-between gap-3 overflow-hidden rounded-lg border bg-card no-underline transition-colors hover:bg-accent/40"
    >
      <div class="flex min-w-0 flex-1 flex-col justify-between gap-1 px-3 py-2">
        <div class="min-w-0">
          <p class="truncate text-sm font-medium text-foreground">{{ node.attrs.title || linkHost(url) }}</p>
          <p v-if="node.attrs.description" class="mt-0.5 line-clamp-1 text-xs text-muted-foreground">{{ node.attrs.description }}</p>
        </div>
        <div class="flex items-center gap-1.5 text-[11px] text-muted-foreground">
          <img
            v-if="node.attrs.icon && !iconBroken" :src="node.attrs.icon" alt=""
            class="size-3 shrink-0 rounded-xs object-contain" @error="iconBroken = true"
          />
          <Globe v-else class="size-3 shrink-0" />
          <span class="truncate">{{ host }}</span>
        </div>
      </div>
      <img
        v-if="node.attrs.image && !imageBroken" :src="node.attrs.image" alt=""
        class="hidden w-32 shrink-0 self-stretch border-l object-cover sm:block" loading="lazy" @error="imageBroken = true"
      />
    </a>
  </NodeViewWrapper>
</template>
