import { getSchema } from '@tiptap/core'
import { StarterKit } from '@tiptap/starter-kit'
import { expect, test } from 'vitest'
import { EDITOR_FONTS, FontFamily, NOTE_COLORS, TextColor, TextHighlight } from './TextStyleMarks'

test('TextColor, TextHighlight, and FontFamily marks register cleanly in schema', () => {
  const schema = getSchema([StarterKit, TextColor, TextHighlight, FontFamily])

  expect(schema.marks.textColor).toBeDefined()
  expect(schema.marks.textHighlight).toBeDefined()
  expect(schema.marks.fontFamily).toBeDefined()

  const colorMark = schema.marks.textColor.create({ color: 'blue' })
  const hlMark = schema.marks.textHighlight.create({ color: 'yellow' })
  const fontMark = schema.marks.fontFamily.create({ font: 'serif' })

  expect(schema.marks.textColor.spec.toDOM!(colorMark, true)).toEqual([
    'span',
    { 'data-text-color': 'blue', style: 'color: var(--note-text-blue)' },
    0,
  ])
  expect(schema.marks.textHighlight.spec.toDOM!(hlMark, true)).toEqual([
    'mark',
    { 'data-text-highlight': 'yellow', style: 'background-color: var(--note-hl-yellow)' },
    0,
  ])
  expect(schema.marks.fontFamily.spec.toDOM!(fontMark, true)).toEqual([
    'span',
    { 'data-font': 'serif', style: 'font-family: Georgia, Cambria, "Times New Roman", serif' },
    0,
  ])

  expect(NOTE_COLORS.length).toBe(8)
  expect(EDITOR_FONTS.map((f) => f.id)).toEqual(['sans', 'serif', 'mono'])
})
