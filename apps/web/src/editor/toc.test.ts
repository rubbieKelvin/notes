import { getSchema } from '@tiptap/core'
import { StarterKit } from '@tiptap/starter-kit'
import { expect, test } from 'vitest'
import { extractHeadings } from './toc'

const schema = getSchema([StarterKit])

test('extractHeadings collects non-empty headings in document order', () => {
  const doc = schema.node('doc', null, [
    schema.node('heading', { level: 1 }, [schema.text('Introduction')]),
    schema.node('paragraph', null, [schema.text('Body text')]),
    schema.node('heading', { level: 2 }, [schema.text('   ')]),
    schema.node('heading', { level: 2 }, [schema.text('Details')]),
    schema.node('heading', { level: 3 }, [schema.text('Sub-section')]),
  ])

  const headings = extractHeadings(doc)
  expect(headings.map((h) => ({ level: h.level, text: h.text }))).toEqual([
    { level: 1, text: 'Introduction' },
    { level: 2, text: 'Details' },
    { level: 3, text: 'Sub-section' },
  ])
  expect(headings[0].pos).toBe(0)
})
