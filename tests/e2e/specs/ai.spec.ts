import { GOOD_KEY, MOCK, expect, mockRequests, openEditor, selectText, test, typeInEditor, useMockProvider } from '../support/fixtures'

const SENTENCE = 'I like boxes. They are usually the same size in height, width, and breadth.'

test('without a provider, the AI chat card points to Settings', async ({ page, user: _ }) => {
  await openEditor(page)
  await typeInEditor(page, SENTENCE)
  await selectText(page, 'height')
  await page.keyboard.press('Meta+k')
  const card = page.getByRole('dialog', { name: 'AI chat' })
  await expect(card).toContainText('Add an AI provider in Settings')
  await card.getByRole('button', { name: 'Dismiss' }).click()
  await expect(page.locator('.ai-margin')).toHaveCount(0)
})

test('set up a custom OpenAI-compatible provider in Settings, then chat on highlights', async ({ page, user: _ }) => {
  await openEditor(page)
  await page.getByRole('button', { name: 'Account' }).click()
  await page.getByRole('menuitem', { name: 'Settings' }).click()
  await page.getByRole('tab', { name: 'AI provider' }).click()
  await page.getByRole('combobox', { name: 'Provider' }).click()
  await page.getByRole('option', { name: /^Custom/ }).click()
  await page.getByLabel('Base URL').fill(`${MOCK}/v1`)
  await page.getByLabel('API key').fill('sk-wrong-key-000000')
  await page.getByRole('combobox', { name: 'Model', exact: true }).click() // opening the picker loads the provider's models
  await expect(page.getByRole('alert')).toHaveText('Custom provider rejected that key')
  await page.keyboard.press('Escape')
  await page.getByLabel('API key').fill(GOOD_KEY)
  await page.getByRole('combobox', { name: 'Model', exact: true }).click()
  await expect(page.getByText('2 models available')).toBeVisible()
  await page.getByRole('combobox', { name: 'Search models' }).fill('mock')
  await page.getByRole('option', { name: 'mock-model', exact: true }).click()
  await expect(page.getByRole('combobox', { name: 'Model', exact: true })).toHaveText('mock-model')
  await page.getByRole('button', { name: 'Save' }).click()
  await expect(page.getByText('Custom (OpenAI-compatible URL) · mock-model · key ••••3456')).toBeVisible()
  expect(JSON.stringify(await (await page.request.get('/v1/me')).json())).not.toContain(GOOD_KEY)
  await page.getByRole('button', { name: 'Close' }).click()

  await typeInEditor(page, SENTENCE)
  await selectText(page, 'height')
  await page.keyboard.press('Meta+k')
  const card = page.getByRole('dialog', { name: 'AI chat' })
  await expect(card).toContainText('V = s³')
  const call = (await mockRequests()).filter((r) => r.path === '/v1/chat/completions').at(-1)!
  expect(call.body.model).toBe('mock-model')
  expect(call.body.messages[1].content).toContain('<highlighted>height</highlighted>')

  // Follow-up message inside the Tiptap chat input
  const input = card.locator('.ai-chat-input .ProseMirror')
  await input.click()
  await input.fill('What about volume?')
  await input.press('Enter')
  await expect(card).toContainText('What about volume?')

  await card.getByRole('button', { name: 'Insert below' }).first().click()
  await expect(page.locator('div[data-type=ai-source]')).toContainText('V = s³')
  await expect(page.locator('div[data-type=ai-source]')).toHaveAttribute('data-agent', 'mock-model')
  await expect(page.locator('.ai-margin')).toHaveCount(0)
})

test('Anthropic provider uses the Messages API with low effort and fallbacks', async ({ page, user: _ }) => {
  await useMockProvider(page.request, 'anthropic')
  await openEditor(page)
  await typeInEditor(page, SENTENCE)
  await selectText(page, 'breadth')
  await page.getByRole('button', { name: 'Ask AI' }).click()
  await expect(page.getByRole('dialog', { name: 'AI chat' })).toContainText('V = s³')
  const call = (await mockRequests()).filter((r) => r.path === '/v1/messages').at(-1)!
  expect(call.body).toMatchObject({ model: 'claude-opus-5-5', output_config: { effort: 'low' }, fallbacks: 'default' })
  expect(call.headers['anthropic-version']).toBe('2026-10-21')

  // Esc inside the highlighted word dismisses the note without a trace
  await selectText(page, 'bread')
  await page.keyboard.press('ArrowRight')
  await page.keyboard.press('Escape')
  await expect(page.locator('.ai-margin')).toHaveCount(0)
})

test('AI chat survives reload and opens on hover', async ({ page, user: _ }) => {
  await useMockProvider(page.request)
  await openEditor(page)
  await typeInEditor(page, SENTENCE)
  await selectText(page, 'width')
  await page.keyboard.press('Meta+k')
  await expect(page.getByRole('dialog', { name: 'AI chat' })).toContainText('V = s³')
  await page.waitForTimeout(2500)
  await page.reload()
  const margin = page.locator('.ai-margin')
  await expect(margin).toHaveText('width')
  await margin.hover()
  await expect(page.getByRole('dialog', { name: 'AI chat' })).toContainText('V = s³')
})

test('slash menu inserts an AI marker with summary title and opens chat on hover', async ({ page, user: _ }) => {
  await useMockProvider(page.request)
  await openEditor(page)
  await typeInEditor(page, '/AI Chat')
  await page.keyboard.press('Enter')
  const marker = page.locator('[data-ai-marker-id]')
  await expect(marker).toBeVisible()
  const card = page.getByRole('dialog', { name: 'AI chat' })
  const input = card.locator('.ai-chat-input .ProseMirror')
  await input.fill('Explain Tellegen theorem')
  await input.press('Enter')
  await expect(card).toContainText('V = s³')
  await expect(marker).not.toHaveText('AI Chat')
  await card.getByRole('button', { name: 'Close' }).click()
  await expect(card).toHaveCount(0)
  await marker.hover()
  await expect(card).toContainText('V = s³')
})
