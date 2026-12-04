import { Mark, mergeAttributes } from '@tiptap/core'

export const NOTE_COLOR_IDS = ['grey', 'red', 'orange', 'yellow', 'green', 'blue', 'purple', 'pink'] as const
export type NoteColorId = (typeof NOTE_COLOR_IDS)[number]

export const NOTE_COLORS: { id: NoteColorId; label: string }[] = [
  { id: 'grey', label: 'Grey' },
  { id: 'red', label: 'Red' },
  { id: 'orange', label: 'Orange' },
  { id: 'yellow', label: 'Yellow' },
  { id: 'green', label: 'Green' },
  { id: 'blue', label: 'Blue' },
  { id: 'purple', label: 'Purple' },
  { id: 'pink', label: 'Pink' },
]

export const EDITOR_FONTS = [
  { id: 'sans', label: 'Default', css: '' },
  { id: 'serif', label: 'Serif', css: 'Georgia, Cambria, "Times New Roman", serif' },
  { id: 'mono', label: 'Mono', css: 'ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace' },
] as const
export type EditorFontId = (typeof EDITOR_FONTS)[number]['id']

const COLOR_SET = new Set<string>(NOTE_COLOR_IDS)
const fontCss = (id: string | null | undefined) => EDITOR_FONTS.find((f) => f.id === id && f.css)?.css ?? null

declare module '@tiptap/core' {
  interface Commands<ReturnType> {
    textColor: {
      setTextColor: (color: NoteColorId) => ReturnType
      unsetTextColor: () => ReturnType
    }
    textHighlight: {
      setTextHighlight: (color: NoteColorId) => ReturnType
      unsetTextHighlight: () => ReturnType
    }
    fontFamily: {
      setFontFamily: (font: EditorFontId) => ReturnType
      unsetFontFamily: () => ReturnType
    }
  }
}

export const TextColor = Mark.create({
  name: 'textColor',

  addAttributes() {
    return {
      color: {
        default: null,
        parseHTML: (el) => {
          const id = el.getAttribute('data-text-color')
          return id && COLOR_SET.has(id) ? id : null
        },
        renderHTML: (attrs) => (attrs.color && COLOR_SET.has(attrs.color)
          ? { 'data-text-color': attrs.color, style: `color: var(--note-text-${attrs.color})` }
          : {}),
      },
    }
  },

  parseHTML() {
    return [{ tag: 'span[data-text-color]' }]
  },

  renderHTML({ HTMLAttributes }) {
    return ['span', mergeAttributes(HTMLAttributes), 0]
  },

  addCommands() {
    return {
      setTextColor: (color) => ({ commands }) => commands.setMark(this.name, { color }),
      unsetTextColor: () => ({ commands }) => commands.unsetMark(this.name),
    }
  },
})

export const TextHighlight = Mark.create({
  name: 'textHighlight',

  addAttributes() {
    return {
      color: {
        default: null,
        parseHTML: (el) => {
          const id = el.getAttribute('data-text-highlight')
          return id && COLOR_SET.has(id) ? id : null
        },
        renderHTML: (attrs) => (attrs.color && COLOR_SET.has(attrs.color)
          ? { 'data-text-highlight': attrs.color, style: `background-color: var(--note-hl-${attrs.color})` }
          : {}),
      },
    }
  },

  parseHTML() {
    return [{ tag: 'mark[data-text-highlight]' }]
  },

  renderHTML({ HTMLAttributes }) {
    return ['mark', mergeAttributes(HTMLAttributes), 0]
  },

  addCommands() {
    return {
      setTextHighlight: (color) => ({ commands }) => commands.setMark(this.name, { color }),
      unsetTextHighlight: () => ({ commands }) => commands.unsetMark(this.name),
    }
  },
})

export const FontFamily = Mark.create({
  name: 'fontFamily',

  addAttributes() {
    return {
      font: {
        default: null,
        parseHTML: (el) => {
          const id = el.getAttribute('data-font')
          return fontCss(id) ? id : null
        },
        renderHTML: (attrs) => {
          const css = fontCss(attrs.font)
          return css ? { 'data-font': attrs.font, style: `font-family: ${css}` } : {}
        },
      },
    }
  },

  parseHTML() {
    return [{ tag: 'span[data-font]' }]
  },

  renderHTML({ HTMLAttributes }) {
    return ['span', mergeAttributes(HTMLAttributes), 0]
  },

  addCommands() {
    return {
      setFontFamily: (font) => ({ commands }) => (font === 'sans'
        ? commands.unsetMark(this.name)
        : commands.setMark(this.name, { font })),
      unsetFontFamily: () => ({ commands }) => commands.unsetMark(this.name),
    }
  },
})
