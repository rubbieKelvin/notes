<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from 'cn'

interface Props {
  from: 'user' | 'assistant'
  class?: HTMLAttributes['class']
}

const props = defineProps<Props>()
</script>

<template>
  <div
    data-slot="ai-message"
    :class="
      cn(
        'group flex w-full max-w-[92%] flex-col gap-1',
        props.from === 'user' ? 'is-user ml-auto justify-end' : 'is-assistant',
        props.class,
      )
    "
  >
    <slot />
  </div>
</template>
