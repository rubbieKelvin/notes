<script setup lang="ts">
import { Moon, Sun } from '@lucide/vue'
import { ref } from 'vue'
import { api, ApiError, errorText } from './api'
import { useTheme } from './theme'
import { ago } from './noteArt'
import { Button } from '@/components/ui/button'

/** /public/@username: someone's public notes. Exists only while they have at least one. */
const props = defineProps<{ username: string }>()
const { isDark, toggle: toggleTheme } = useTheme()
type Profile = { name: string; username: string; notes: { id: string; title: string; description: string; updated_at: string }[] }

const profile = ref<Profile>()
const missing = ref(false)
const error = ref('')
api<Profile>(`/v1/public/@${props.username}`)
  .then((p) => { profile.value = p; document.title = `${p.name} (@${p.username})` })
  .catch((e) => (e instanceof ApiError && e.status === 404 ? (missing.value = true) : (error.value = errorText(e))))
</script>

<template>
  <header class="flex items-center justify-end gap-1 px-4 py-3">
    <Button variant="ghost" size="icon-sm" :aria-label="isDark ? 'Switch to light theme' : 'Switch to dark theme'" :title="isDark ? 'Light theme' : 'Dark theme'" @click="toggleTheme">
      <component :is="isDark ? Sun : Moon" class="size-4" />
    </Button>
    <Button as="a" href="/" variant="ghost" size="sm">opennotes</Button>
  </header>
  <main v-if="profile" class="mx-auto max-w-5xl px-4 pb-20 sm:px-6 sm:pb-24">
    <section class="flex flex-col items-center gap-4 py-8 text-center sm:flex-row sm:gap-5 sm:py-10 sm:text-left">
      <span class="grid size-16 shrink-0 place-items-center rounded-full bg-primary/10 text-2xl uppercase text-primary sm:size-20 sm:text-3xl">{{ profile.name[0] }}</span>
      <div>
        <h1 class="text-2xl tracking-tight sm:text-3xl">{{ profile.name }}</h1>
        <p class="text-muted-foreground">@{{ profile.username }} · {{ profile.notes.length }} public {{ profile.notes.length === 1 ? 'note' : 'notes' }}</p>
      </div>
    </section>
    <ul class="grid grid-cols-[repeat(auto-fill,minmax(15rem,1fr))] gap-4" aria-label="Public notes">
      <li v-for="n in profile.notes" :key="n.id">
        <a :href="`/public/@${profile.username}/${n.id}`" class="group block overflow-hidden rounded-lg border bg-card transition-shadow hover:shadow-md focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none" data-note-card>
          <div class="h-32 overflow-hidden bg-muted" aria-hidden="true">
            <img :src="`/v1/public/@${profile.username}/${n.id}/thumbnail`" :alt="n.title || 'Untitled'" class="h-full w-full object-cover object-top transition-transform group-hover:scale-[1.03]" loading="lazy" />
          </div>
          <div class="grid gap-1 p-3">
            <h2 class="truncate text-sm font-medium">{{ n.title || 'Untitled' }}</h2>
            <p class="line-clamp-2 min-h-8 text-xs" :class="n.description ? 'text-muted-foreground' : 'text-muted-foreground/50 italic'">{{ n.description || 'No description' }}</p>
            <p class="text-[11px] text-muted-foreground">Updated {{ ago(n.updated_at) }}</p>
          </div>
        </a>
      </li>
    </ul>
  </main>
  <main v-else-if="missing" class="grid min-h-[70vh] place-items-center px-6 text-center" role="alert">
    <div>
      <h1 class="text-xl">Nothing public here</h1>
      <p class="mt-2 text-sm text-muted-foreground">@{{ username }} hasn't published any notes, or doesn't exist.</p>
    </div>
  </main>
  <p v-else-if="error" role="alert" class="p-8 text-sm text-destructive">Couldn't load this profile: {{ error }}</p>
</template>
