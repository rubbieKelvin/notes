import { Extension } from '@tiptap/core'
import type { Node as PMNode } from '@tiptap/pm/model'
import { Plugin, PluginKey, TextSelection } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'

export type SearchMatch = { from: number; to: number }
export type SearchOptions = { caseSensitive: boolean; wholeWord: boolean }
export type SearchState = {
  query: string
  options: SearchOptions
  matches: SearchMatch[]
  index: number
  decorations: DecorationSet
}

export const searchPluginKey = new PluginKey<SearchState>('searchAndReplace')

const WORD_CHAR = /[\p{L}\p{N}_]/u

/** Collects all matches of `query` within `doc` textblocks, mapping text offsets to exact PM positions. */
export function findMatches(doc: PMNode, query: string, options: SearchOptions): SearchMatch[] {
  if (!query) return []
  const needle = options.caseSensitive ? query : query.toLowerCase()
  const matches: SearchMatch[] = []

  doc.descendants((node, pos) => {
    if (!node.isTextblock) return true

    // Build concatenated text and a parallel array mapping each char index to its PM document position.
    let text = ''
    const positions: number[] = []
    node.forEach((child, offset) => {
      if (!child.isText || !child.text) return
      const start = pos + 1 + offset
      for (let i = 0; i < child.text.length; i++) {
        text += child.text[i]
        positions.push(start + i)
      }
    })

    if (!text) return false
    const haystack = options.caseSensitive ? text : text.toLowerCase()
    let fromIdx = 0
    while (fromIdx <= haystack.length - needle.length) {
      const idx = haystack.indexOf(needle, fromIdx)
      if (idx === -1) break
      const endIdx = idx + needle.length
      if (options.wholeWord) {
        const before = idx > 0 ? text[idx - 1] : ''
        const after = endIdx < text.length ? text[endIdx] : ''
        if ((before && WORD_CHAR.test(before)) || (after && WORD_CHAR.test(after))) {
          fromIdx = idx + 1
          continue
        }
      }
      matches.push({ from: positions[idx], to: positions[endIdx - 1] + 1 })
      fromIdx = endIdx
    }
    return false
  })

  return matches
}

function buildDecorations(doc: PMNode, matches: SearchMatch[], index: number): DecorationSet {
  if (!matches.length) return DecorationSet.empty
  const decos = matches.map((m, i) =>
    Decoration.inline(m.from, m.to, { class: i === index ? 'search-match search-match-active' : 'search-match' }),
  )
  return DecorationSet.create(doc, decos)
}

function scrollMatchIntoView(view: { domAtPos: (pos: number) => { node: Node; offset: number } }, match: SearchMatch | undefined) {
  if (!match || typeof window === 'undefined') return
  try {
    const { node } = view.domAtPos(match.from)
    const el = node.nodeType === Node.ELEMENT_NODE ? (node as Element) : node.parentElement
    el?.scrollIntoView({ block: 'center', behavior: 'smooth' })
  } catch {
    // Ignore if position is not mounted
  }
}

declare module '@tiptap/core' {
  interface Commands<ReturnType> {
    searchAndReplace: {
      setSearchTerm: (query: string) => ReturnType
      setSearchOptions: (options: Partial<SearchOptions>) => ReturnType
      nextSearchMatch: () => ReturnType
      prevSearchMatch: () => ReturnType
      replaceCurrentMatch: (replacement: string) => ReturnType
      replaceAllMatches: (replacement: string) => ReturnType
      clearSearch: () => ReturnType
    }
  }
}

type SearchMeta =
  | { type: 'query'; query: string }
  | { type: 'options'; options: Partial<SearchOptions> }
  | { type: 'index'; index: number }
  | { type: 'clear' }

export const SearchAndReplace = Extension.create({
  name: 'searchAndReplace',

  addCommands() {
    return {
      setSearchTerm: (query) => ({ state, dispatch }) => {
        if (dispatch) dispatch(state.tr.setMeta(searchPluginKey, { type: 'query', query } satisfies SearchMeta))
        return true
      },
      setSearchOptions: (options) => ({ state, dispatch }) => {
        if (dispatch) dispatch(state.tr.setMeta(searchPluginKey, { type: 'options', options } satisfies SearchMeta))
        return true
      },
      nextSearchMatch: () => ({ state, dispatch, view }) => {
        const s = searchPluginKey.getState(state)
        if (!s || !s.matches.length) return false
        const next = (s.index + 1) % s.matches.length
        if (dispatch) {
          dispatch(state.tr.setMeta(searchPluginKey, { type: 'index', index: next } satisfies SearchMeta))
          scrollMatchIntoView(view, s.matches[next])
        }
        return true
      },
      prevSearchMatch: () => ({ state, dispatch, view }) => {
        const s = searchPluginKey.getState(state)
        if (!s || !s.matches.length) return false
        const prev = (s.index - 1 + s.matches.length) % s.matches.length
        if (dispatch) {
          dispatch(state.tr.setMeta(searchPluginKey, { type: 'index', index: prev } satisfies SearchMeta))
          scrollMatchIntoView(view, s.matches[prev])
        }
        return true
      },
      replaceCurrentMatch: (replacement) => ({ state, dispatch, view }) => {
        const s = searchPluginKey.getState(state)
        const match = s?.matches[s.index]
        if (!s || !match) return false
        if (dispatch) {
          const tr = state.tr.insertText(replacement, match.from, match.to)
          tr.setSelection(TextSelection.create(tr.doc, match.from + replacement.length))
          dispatch(tr)
          const updated = searchPluginKey.getState(view.state)
          if (updated?.matches.length) scrollMatchIntoView(view, updated.matches[updated.index])
        }
        return true
      },
      replaceAllMatches: (replacement) => ({ state, dispatch }) => {
        const s = searchPluginKey.getState(state)
        if (!s || !s.matches.length) return false
        if (dispatch) {
          const tr = state.tr
          for (let i = s.matches.length - 1; i >= 0; i--) {
            const m = s.matches[i]
            tr.insertText(replacement, m.from, m.to)
          }
          dispatch(tr)
        }
        return true
      },
      clearSearch: () => ({ state, dispatch }) => {
        if (dispatch) dispatch(state.tr.setMeta(searchPluginKey, { type: 'clear' } satisfies SearchMeta))
        return true
      },
    }
  },

  addProseMirrorPlugins() {
    return [
      new Plugin<SearchState>({
        key: searchPluginKey,
        state: {
          init: () => ({
            query: '',
            options: { caseSensitive: false, wholeWord: false },
            matches: [],
            index: 0,
            decorations: DecorationSet.empty,
          }),
          apply(tr, prev, _oldState, newState) {
            const meta = tr.getMeta(searchPluginKey) as SearchMeta | undefined
            if (meta?.type === 'clear') {
              return { ...prev, query: '', matches: [], index: 0, decorations: DecorationSet.empty }
            }

            let query = prev.query
            let options = prev.options
            let index = prev.index
            let recompute = tr.docChanged

            if (meta?.type === 'query') {
              query = meta.query
              index = 0
              recompute = true
            } else if (meta?.type === 'options') {
              options = { ...options, ...meta.options }
              index = 0
              recompute = true
            } else if (meta?.type === 'index') {
              index = meta.index
            }

            if (!recompute && !meta) return prev

            const matches = recompute ? findMatches(newState.doc, query, options) : prev.matches
            const clampedIndex = matches.length ? Math.min(index, matches.length - 1) : 0
            return {
              query,
              options,
              matches,
              index: clampedIndex,
              decorations: buildDecorations(newState.doc, matches, clampedIndex),
            }
          },
        },
        props: {
          decorations(state) {
            return searchPluginKey.getState(state)?.decorations ?? DecorationSet.empty
          },
        },
      }),
    ]
  },
})
