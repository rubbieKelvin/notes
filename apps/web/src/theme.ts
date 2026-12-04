import { usePreferredDark, useStorage } from '@vueuse/core'
import { computed, watchEffect } from 'vue'

export type ThemePreference = 'light' | 'dark' | 'system'

const preference = useStorage<ThemePreference>('opennotes:theme', 'system')
const prefersDark = usePreferredDark()

const isDark = computed(() =>
  preference.value === 'system' ? prefersDark.value : preference.value === 'dark',
)

watchEffect(() => {
  if (typeof document === 'undefined') return
  const root = document.documentElement
  root.classList.toggle('dark', isDark.value)
  root.style.colorScheme = isDark.value ? 'dark' : 'light'
})

export function useTheme() {
  return {
    preference,
    isDark,
    setTheme: (next: ThemePreference) => {
      preference.value = next
    },
    toggle: () => {
      preference.value = isDark.value ? 'light' : 'dark'
    },
  }
}
