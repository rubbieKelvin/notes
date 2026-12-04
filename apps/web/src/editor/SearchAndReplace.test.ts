import { getSchema } from '@tiptap/core'
import { StarterKit } from '@tiptap/starter-kit'
import { expect, test } from 'vitest'
import { findMatches } from './SearchAndReplace'

const schema = getSchema([StarterKit])

test('findMatches finds text across inline marks and paragraphs', () => {
  const doc = schema.node('doc', null, [
    schema.node('paragraph', null, [
      schema.text('Hello '),
      schema.text('world', [schema.marks.bold.create()]),
      schema.text(' and hello again'),
    ]),
    schema.node('paragraph', null, [schema.text('helloworld')]),
  ])

  const all = findMatches(doc, 'hello', { caseSensitive: false, wholeWord: false })
  expect(all).toHaveLength(3)
  expect(doc.textBetween(all[0].from, all[0].to)).toBe('Hello')
  expect(doc.textBetween(all[1].from, all[1].to)).toBe('hello')
  expect(doc.textBetween(all[2].from, all[2].to)).toBe('hello')

  const exactCase = findMatches(doc, 'hello', { caseSensitive: true, wholeWord: false })
  expect(exactCase).toHaveLength(2)
  expect(doc.textBetween(exactCase[0].from, exactCase[0].to)).toBe('hello')

  const whole = findMatches(doc, 'hello', { caseSensitive: false, wholeWord: true })
  expect(whole).toHaveLength(2)

  // Match spanning across bold mark boundary ("o w")
  const crossMark = findMatches(doc, 'o w', { caseSensitive: false, wholeWord: false })
  expect(crossMark).toHaveLength(1)
  expect(doc.textBetween(crossMark[0].from, crossMark[0].to)).toBe('o w')
})
