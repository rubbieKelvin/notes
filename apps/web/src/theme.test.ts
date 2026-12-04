import { expect, test } from 'vitest'
import { useTheme } from './theme'

test('useTheme switches between light, dark, and system', () => {
  const { preference, isDark, setTheme, toggle } = useTheme()

  expect(preference.value).toBe('system')

  setTheme('dark')
  expect(preference.value).toBe('dark')
  expect(isDark.value).toBe(true)

  toggle()
  expect(preference.value).toBe('light')
  expect(isDark.value).toBe(false)

  toggle()
  expect(preference.value).toBe('dark')
  expect(isDark.value).toBe(true)

  setTheme('system')
  expect(preference.value).toBe('system')
})
