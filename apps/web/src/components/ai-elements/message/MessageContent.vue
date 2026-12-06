<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from 'cn'

const props = defineProps<{ class?: HTMLAttributes['class'] }>()
</script>

<template>
  <div
    data-slot="ai-message-content"
    :class="
      cn(
        'flex flex-col gap-1.5 overflow-hidden text-xs leading-relaxed text-foreground',
        'group-[.is-user]:ml-auto group-[.is-user]:rounded-lg group-[.is-user]:bg-secondary group-[.is-user]:px-2.5 group-[.is-user]:py-1.5',
        props.class,
      )
    "
  >
    <slot />
  </div>
</template>
