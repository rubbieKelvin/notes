<script setup lang="ts">
import { Sparkles } from '@lucide/vue'
import { NodeViewWrapper, nodeViewProps } from '@tiptap/vue-3'
import { requestOpenAiChat } from './aiChatStore'

const props = defineProps(nodeViewProps)
</script>

<template>
  <NodeViewWrapper
    as="span"
    class="inline-flex items-center align-baseline"
    :data-ai-marker-id="props.node.attrs.id"
  >
    <span
      class="inline-flex cursor-pointer items-center gap-1 rounded-full border border-ai-300/70 bg-ai-50 px-2 py-0.5 text-xs font-medium text-ai-700 select-none transition-colors hover:bg-ai-100 dark:border-ai-700/70 dark:bg-ai-700/25 dark:text-ai-300 dark:hover:bg-ai-700/40"
      @click.stop="requestOpenAiChat(props.node.attrs.id, 'marker', true)"
    >
      <Sparkles class="size-3 shrink-0" />
      <span>{{ props.node.attrs.title || 'AI Chat' }}</span>
    </span>
  </NodeViewWrapper>
</template>
