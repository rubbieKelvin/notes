<script setup lang="ts">
defineProps<{ offline?: boolean }>()
defineEmits<{ retry: [] }>()
</script>

<template>
  <div class="grid gap-4 py-2" role="status" aria-label="Loading note content">
    <div class="h-8 w-2/3 animate-pulse rounded-md bg-muted" />
    <div class="mt-2 grid gap-2.5">
      <div class="h-4 w-full animate-pulse rounded bg-muted/80" />
      <div class="h-4 w-11/12 animate-pulse rounded bg-muted/80" />
      <div class="h-4 w-4/5 animate-pulse rounded bg-muted/80" />
    </div>
    <div class="mt-4 grid gap-2.5">
      <div class="h-4 w-10/12 animate-pulse rounded bg-muted/70" />
      <div class="h-4 w-full animate-pulse rounded bg-muted/70" />
      <div class="h-4 w-3/4 animate-pulse rounded bg-muted/70" />
    </div>
    <p v-if="offline" class="mt-4 text-xs text-muted-foreground">
      Waiting for connection to load this note…
      <button type="button" class="ml-1 font-medium text-foreground underline" @click="$emit('retry')">Retry</button>
    </p>
  </div>
</template>
