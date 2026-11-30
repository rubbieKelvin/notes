import { answerPrompt, expect, setNoteDetails, openEditor, slash, test, typeInEditor } from '../support/fixtures'

test('slash menu inserts headings and math', async ({ page, user: _ }) => {
  await openEditor(page)
  await page.locator('.ProseMirror').click()
  await page.keyboard.type('/head')
  await expect(page.getByRole('option')).toHaveCount(3)
  await page.keyboard.press('Enter')
  await page.keyboard.type('Boxes')
  await expect(page.locator('.ProseMirror h1')).toHaveText('Boxes')
  await page.keyboard.press('Enter')
  await slash(page, 'math')
  await answerPrompt(page, 'E = mc^2')
  await expect(page.locator('[data-type=block-math] .katex')).toBeVisible()
  await page.keyboard.type('Inline $$a^2$$ ')
  await expect(page.locator('[data-type=inline-math] .katex')).toBeVisible()
})

test('epistemic callouts, clips and runbooks', async ({ page, user: _ }) => {
  await openEditor(page)
  await page.locator('.ProseMirror').click()
  for (const [cmd, text] of [['hypothesis', 'Boxes are cubes.'], ['evidence', 'Measured 3.'], ['contradicts', 'Shoebox.']]) {
    await slash(page, cmd)
    await page.keyboard.type(text)
    await page.keyboard.press('Enter')
    await page.keyboard.press('Enter')
  }
  await expect(page.locator('div[data-type=callout]')).toHaveCount(3)
  expect(await page.locator('div[data-type=callout]').evaluateAll((els) => els.map((e) => (e as HTMLElement).dataset.kind))).toEqual(['hypothesis', 'fact', 'contradicts'])

  await slash(page, 'clip')
  await answerPrompt(page, 'https://www.youtube.com/watch?v=abc 14:22-15:08')
  await page.keyboard.type('Boxes are everywhere.')
  await expect(page.locator('[data-type=clip] a')).toHaveAttribute('href', 'https://www.youtube.com/watch?v=abc&t=862s')
  await expect(page.locator('[data-type=clip] a')).toHaveText('14:22 – 15:08')
  await page.keyboard.press('Enter')

  await slash(page, 'runbook')
  await page.keyboard.type('psql -c "select 1"')
  const runbook = page.locator('[data-type=runbook]')
  const status = runbook.locator('[data-runbook-status]')
  await expect(status).toHaveText('Untested')
  await status.click()
  await page.getByRole('menuitem', { name: 'Works' }).click()
  await expect(status).toHaveText('Works')
  // one box: the code area has no border of its own
  await expect(runbook.locator('pre')).toHaveCSS('border-top-width', '0px')
  await runbook.screenshot({ path: 'test-results/runbook.png' })
})

test('writing and title persist on the server and sync live across tabs', async ({ page, context, user: _ }) => {
  await openEditor(page)
  await typeInEditor(page, 'I like boxes.')
  await setNoteDetails(page, 'Box Geometry')

  const second = await context.newPage()
  await second.goto(page.url())
  await expect(second.locator('.ProseMirror')).toContainText('I like boxes.')
  await expect(second.getByRole('button', { name: 'Switch note' })).toHaveText('Box Geometry')
  await second.locator('.ProseMirror').click()
  await second.keyboard.press('End')
  await second.keyboard.type(' From tab two.')
  await expect(page.locator('.ProseMirror')).toContainText('From tab two.')
  await second.close()

  await page.waitForTimeout(2500) // server persists every 2s
  await page.reload()
  await expect(page.locator('.ProseMirror')).toContainText('I like boxes. From tab two.')
  await expect(page).toHaveTitle('Box Geometry · opennotes')
})

test('the note switcher searches, switches, and creates notes', async ({ page, user: _ }) => {
  const first = await openEditor(page)
  await typeInEditor(page, 'first page')
  await setNoteDetails(page, 'Box Geometry', 'Volumes and nets')
  await page.getByRole('button', { name: 'Switch note' }).click()
  await page.getByRole('button', { name: 'New page' }).click()
  await expect(page).not.toHaveURL(new RegExp(first))
  await expect(page.locator('.ProseMirror')).not.toContainText('first page')

  // search by description, then Enter opens the match
  await page.getByRole('button', { name: 'Switch note' }).click()
  await page.getByRole('combobox', { name: 'Search notes' }).fill('nets')
  await expect(page.getByRole('option')).toHaveCount(1)
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL(new RegExp(first))
  await expect(page.locator('.ProseMirror')).toContainText('first page')

  // no match: the footer offers to create a note with that title
  await page.getByRole('button', { name: 'Switch note' }).click()
  await page.getByRole('combobox', { name: 'Search notes' }).fill('Prisms')
  await page.getByRole('button', { name: 'Create “Prisms”' }).click()
  await expect(page.getByRole('button', { name: 'Switch note' })).toHaveText('Prisms')
  await expect(page).toHaveTitle('Prisms · opennotes')
})

test('all notes page shows every note as a card', async ({ page, user: _ }) => {
  await openEditor(page)
  await setNoteDetails(page, 'Box Geometry', 'Volumes and nets')
  await page.waitForTimeout(2500) // the list reads what the server last persisted
  await page.getByRole('button', { name: 'Switch note' }).click()
  await page.getByRole('link', { name: 'See all notes' }).click()
  await expect(page).toHaveURL(/\/notes$/)
  const card = page.locator('[data-note-card]', { hasText: 'Box Geometry' })
  await expect(card).toContainText('Volumes and nets')
  await card.click()
  await expect(page).toHaveURL(/\/d\//)
})

test('note blocks get their own toolbar: switch callout kind, unwrap, delete', async ({ page, user: _ }) => {
  await openEditor(page)
  await page.locator('.ProseMirror').click()
  await slash(page, 'hypothesis')
  await page.keyboard.type('Boxes are cubes.')
  const toolbar = page.getByRole('toolbar', { name: 'Callout actions' })
  await expect(toolbar).toBeVisible()
  await toolbar.getByRole('button', { name: 'Evidence' }).click()
  await expect(page.locator('div[data-type=callout]')).toHaveAttribute('data-kind', 'fact')
  await expect(page.locator('.ProseMirror')).toBeFocused() // toolbar keeps you writing
  await toolbar.getByRole('button', { name: 'Unwrap' }).click()
  await expect(page.locator('div[data-type=callout]')).toHaveCount(0)
  await expect(page.locator('.ProseMirror p', { hasText: 'Boxes are cubes.' })).toBeVisible()

  await page.keyboard.press('End')
  await page.keyboard.press('Enter')
  await slash(page, 'runbook')
  await page.keyboard.type('ls -la')
  await page.getByRole('toolbar', { name: 'Runbook actions' }).getByRole('button', { name: 'Delete runbook' }).click()
  await expect(page.locator('[data-type=runbook]')).toHaveCount(0)
})

test('table block: insert via slash menu, edit cells, add/delete rows & columns, delete', async ({ page, user: _ }) => {
  await openEditor(page)
  await page.locator('.ProseMirror').click()
  await slash(page, 'table')
  const table = page.locator('.ProseMirror table')
  await expect(table).toBeVisible()
  await expect(table.locator('tr')).toHaveCount(3)
  await expect(table.locator('tr').first().locator('th')).toHaveCount(3)

  await page.keyboard.type('Name')
  await page.keyboard.press('Tab')
  await page.keyboard.type('Value')
  await expect(table.locator('th').nth(0)).toHaveText('Name')
  await expect(table.locator('th').nth(1)).toHaveText('Value')

  const toolbar = page.getByRole('toolbar', { name: 'Table actions' })
  await expect(toolbar).toBeVisible()
  await toolbar.getByRole('button', { name: 'Add row after' }).click()
  await expect(table.locator('tr')).toHaveCount(4)
  await toolbar.getByRole('button', { name: 'Add column after' }).click()
  await expect(table.locator('tr').first().locator('th')).toHaveCount(4)
  await toolbar.getByRole('button', { name: 'Delete column' }).click()
  await expect(table.locator('tr').first().locator('th')).toHaveCount(3)
  await toolbar.getByRole('button', { name: 'Delete row' }).click()
  await expect(table.locator('tr')).toHaveCount(3)
  await toolbar.getByRole('button', { name: 'Delete table' }).click()
  await expect(table).toHaveCount(0)
})

test('links: bookmark, embed, plain text link, and hover card with title and thumbnail', async ({ page, user: _ }) => {
  await page.route('**/v1/links/preview*', (route) => {
    const url = new URL(route.request().url()).searchParams.get('url') ?? ''
    if (url.includes('no-thumb')) {
      return route.fulfill({ json: { url, title: 'No Thumb Page', description: '', image: '', siteName: 'example.com', icon: '' } })
    }
    return route.fulfill({
      json: {
        url,
        title: 'Example Video',
        description: 'A great walkthrough',
        image: 'data:image/svg+xml;utf8,<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect width="40" height="30" fill="%232563eb"/></svg>',
        siteName: 'YouTube',
        icon: '',
      },
    })
  })

  await openEditor(page)
  await page.locator('.ProseMirror').click()
  await slash(page, 'bookmark')
  await answerPrompt(page, 'https://www.youtube.com/watch?v=dQw4w9WgXcQ')

  const card = page.locator('[data-type=link-card]')
  await expect(card).toHaveAttribute('data-mode', 'bookmark')
  await expect(card).toContainText('Example Video')

  const toolbar = page.getByRole('toolbar', { name: 'Link actions' })
  await expect(toolbar).toBeVisible()
  await toolbar.getByRole('button', { name: 'Embed' }).click()
  await expect(card).toHaveAttribute('data-mode', 'embed')
  await expect(card.locator('iframe')).toHaveAttribute('src', /youtube-nocookie\.com\/embed\/dQw4w9WgXcQ/)

  await toolbar.getByRole('button', { name: 'Plain link' }).click()
  await expect(card).toHaveCount(0)
  const link = page.locator('.ProseMirror a[href="https://www.youtube.com/watch?v=dQw4w9WgXcQ"]')
  await expect(link).toHaveText('Example Video')

  // Hovering a plain link with title + thumbnail shows the hover card
  await link.hover()
  const hoverCard = page.getByRole('dialog', { name: 'Link preview' })
  await expect(hoverCard).toBeVisible()
  await expect(hoverCard).toContainText('Example Video')
  await hoverCard.getByRole('button', { name: 'Bookmark' }).click()
  await expect(card).toHaveAttribute('data-mode', 'bookmark')

  // Hovering a plain link without a thumbnail does not show the hover card
  await page.locator('.ProseMirror').click()
  await page.keyboard.press('Enter')
  await page.keyboard.type('no-thumb ')
  await page.keyboard.press('Shift+Home')
  await page.getByRole('button', { name: 'link', exact: true }).click()
  await answerPrompt(page, 'https://example.com/no-thumb')
  await page.locator('.ProseMirror a[href="https://example.com/no-thumb"]').hover()
  await page.waitForTimeout(300)
  await expect(hoverCard).toBeHidden()
})

test('pasting a recognizable link like YouTube turns into an embed', async ({ page, user: _ }) => {
  await page.route('**/v1/links/preview*', (route) => {
    const url = new URL(route.request().url()).searchParams.get('url') ?? ''
    return route.fulfill({ json: { url, title: 'Pasted Video', description: '', image: '', siteName: 'YouTube', icon: '' } })
  })
  await openEditor(page)
  await page.locator('.ProseMirror').click()
  await page.evaluate(() => {
    const dt = new DataTransfer()
    dt.setData('text/plain', 'https://youtu.be/dQw4w9WgXcQ')
    document.querySelector('.ProseMirror')!.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }))
  })
  const card = page.locator('[data-type=link-card]')
  await expect(card).toHaveAttribute('data-mode', 'embed')
  await expect(card.locator('iframe')).toHaveAttribute('src', /youtube-nocookie\.com\/embed\/dQw4w9WgXcQ/)
})

test('code block has language selection and highlights syntax', async ({ page, user: _ }) => {
  await openEditor(page)
  await page.locator('.ProseMirror').click()
  await slash(page, 'code')
  await page.keyboard.type('const x: number = 42')
  const block = page.locator('[data-type=code-block]')
  const langBtn = block.getByRole('button', { name: 'Code language' })
  await expect(langBtn).toHaveText('Plain text')
  await langBtn.click()
  await page.getByRole('menuitem', { name: 'TypeScript' }).click()
  await expect(langBtn).toHaveText('TypeScript')
  await expect(block.locator('code')).toHaveClass(/language-typescript/)
})
