import { describe, expect, it } from 'vitest'
import { markdownToRichHtml } from './aiChatStore'

describe('markdownToRichHtml', () => {
  it('converts block and inline LaTeX math into Tiptap math nodes without mangling backslashes', () => {
    const md = [
      'Equation:',
      '$$',
      '\\begin{bmatrix} G & B \\\\ C & D \\end{bmatrix} \\begin{bmatrix} v \\\\ i \\end{bmatrix} = \\begin{bmatrix} I \\\\ E \\end{bmatrix}',
      '$$',
      'Where $V = s^3$ and `$HOME` stays literal.',
    ].join('\n')

    const html = markdownToRichHtml(md)
    expect(html).toContain('<div data-type="block-math" data-latex="\\begin{bmatrix} G &amp; B \\\\ C &amp; D \\end{bmatrix}')
    expect(html).toContain('<span data-type="inline-math" data-latex="V = s^3"></span>')
    expect(html).toContain('<code>$HOME</code>')
    expect(html).not.toContain('<h1>')
  })
})
