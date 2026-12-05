<script setup lang="ts">
import { BookOpen, HardDrive, LayoutGrid, LogOut, Monitor, Moon, Settings, Sun, Upload } from '@lucide/vue'
import { onBeforeUnmount, ref } from 'vue'
import { api, displayName, errorText, importMarkdownFile, type Me } from './api'
import { toast } from './ui/feedback'
import { useTheme } from './theme'
import SettingsDialog from './SettingsDialog.vue'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuRadioGroup, DropdownMenuRadioItem, DropdownMenuSeparator, DropdownMenuSub, DropdownMenuSubContent, DropdownMenuSubTrigger, DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'

defineProps<{ me: Me }>()
const { preference, isDark } = useTheme()
const settings = ref<InstanceType<typeof SettingsDialog>>()

// Other parts of the app (the MCP dialog) open Settings without holding a reference to it.
const openSettings = (e?: Event) => settings.value?.show((e as CustomEvent<string> | undefined)?.detail)
window.addEventListener('opennotes:settings', openSettings)
onBeforeUnmount(() => window.removeEventListener('opennotes:settings', openSettings))

const allNotes = () => location.assign('/notes')
const docsSpaces = () => location.assign('/spaces')
const files = () => location.assign('/files')
const importInput = ref<HTMLInputElement>()

async function onImportFile(e: Event) {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  input.value = ''
  if (!file) return
  try {
    location.assign(`/d/${await importMarkdownFile(file)}`)
  } catch (err) {
    toast(errorText(err), 'error')
  }
}

async function signOut() {
  await api('/v1/auth/logout', { method: 'POST' })
  location.assign('/')
}
</script>

<template>
  <DropdownMenu :modal="false">
    <DropdownMenuTrigger as-child>
      <Button variant="ghost" size="icon-sm" class="rounded-full p-0" aria-label="Account" :title="me.email">
        <span class="grid size-7 place-items-center rounded-full bg-primary/10 text-xs font-medium uppercase text-primary">{{ displayName(me)[0] }}</span>
      </Button>
    </DropdownMenuTrigger>
    <DropdownMenuContent align="start" class="w-64">
      <DropdownMenuLabel class="flex items-center gap-2 font-normal">
        <span class="grid size-8 shrink-0 place-items-center rounded-full bg-primary/10 text-sm font-medium uppercase text-primary">{{ displayName(me)[0] }}</span>
        <span class="grid min-w-0">
          <span class="truncate text-sm font-medium">{{ displayName(me) }}</span>
          <span class="truncate text-xs text-muted-foreground">{{ me.email }}</span>
        </span>
      </DropdownMenuLabel>
      <DropdownMenuSeparator />
      <DropdownMenuItem @select="allNotes"><LayoutGrid />All notes</DropdownMenuItem>
      <DropdownMenuItem @select="docsSpaces"><BookOpen />Docs</DropdownMenuItem>
      <DropdownMenuItem @select="files"><HardDrive />Files</DropdownMenuItem>
      <DropdownMenuItem @select="importInput?.click()"><Upload />Import Markdown…</DropdownMenuItem>
      <DropdownMenuSub>
        <DropdownMenuSubTrigger>
          <component :is="preference === 'system' ? Monitor : isDark ? Moon : Sun" />
          Theme
        </DropdownMenuSubTrigger>
        <DropdownMenuSubContent>
          <DropdownMenuRadioGroup v-model="preference">
            <DropdownMenuRadioItem value="light"><Sun />Light</DropdownMenuRadioItem>
            <DropdownMenuRadioItem value="dark"><Moon />Dark</DropdownMenuRadioItem>
            <DropdownMenuRadioItem value="system"><Monitor />System</DropdownMenuRadioItem>
          </DropdownMenuRadioGroup>
        </DropdownMenuSubContent>
      </DropdownMenuSub>
      <DropdownMenuItem @select="openSettings()"><Settings />Settings</DropdownMenuItem>
      <DropdownMenuSeparator />
      <DropdownMenuItem @select="signOut"><LogOut />Sign out</DropdownMenuItem>
    </DropdownMenuContent>
  </DropdownMenu>
  <SettingsDialog ref="settings" :me="me" />
  <input ref="importInput" type="file" accept=".md,.markdown,.txt,text/markdown,text/plain" class="hidden" @change="onImportFile" />
</template>
