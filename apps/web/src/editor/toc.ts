import type { Node as PMNode } from '@tiptap/pm/model'

export type TocHeading = {
  id: string
  level: number
  text: string
  pos: number
}

/** Extracts non-empty headings in document order from a ProseMirror document. */
export function extractHeadings(doc: PMNode): TocHeading[] {
  const headings: TocHeading[] = []
  doc.descendants((node, pos) => {
    if (node.type.name === 'heading') {
      const text = node.textContent.trim()
      if (text) {
        const level = Number(node.attrs.level ?? 1)
        headings.push({ id: `h-${pos}`, level, text, pos })
      }
      return false
    }
    return true
  })
  return headings
}
