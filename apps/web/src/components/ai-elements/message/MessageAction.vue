<script setup lang="ts">
import type { HTMLAttributes } from 'vue'
import { cn } from 'cn'
import { Button, type ButtonVariants } from '@/components/ui/button'

interface Props {
  label?: string
  tooltip?: string
  variant?: ButtonVariants['variant']
  size?: ButtonVariants['size']
  class?: HTMLAttributes['class']
}

const props = withDefaults(defineProps<Props>(), {
  variant: 'ghost',
  size: 'xs',
})
</script>

<template>
  <Button
    type="button"
    :variant="props.variant"
    :size="props.size"
    :title="props.tooltip || props.label"
    :aria-label="props.label || props.tooltip"
    :class="cn('h-6 gap-1 px-1.5 text-[11px] text-muted-foreground hover:text-foreground', props.class)"
  >
    <slot />
  </Button>
</template>
