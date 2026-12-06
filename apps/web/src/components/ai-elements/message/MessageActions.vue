<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from 'cn'

const props = defineProps<{ class?: HTMLAttributes['class'] }>()
</script>

<template>
  <div data-slot="ai-message-actions" :class="cn('flex items-center gap-1', props.class)">
    <slot />
  </div>
</template>
