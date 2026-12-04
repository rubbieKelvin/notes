import type { Editor } from '@tiptap/core'
import { shallowRef } from 'vue'

export type MathPopoverRequest = {
  editor: Editor
  kind: 'inline' | 'block'
  /** Set when editing an existing math node; undefined when inserting a new one. */
  pos?: number
  /** Cursor position when inserting a new math node. */
  anchorPos: number
  initialLatex: string
}

export const activeMathPopover = shallowRef<MathPopoverRequest | null>(null)

export function openMathPopover(req: MathPopoverRequest) {
  activeMathPopover.value = req
}

export function closeMathPopover() {
  activeMathPopover.value = null
}
