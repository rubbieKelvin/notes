import type { Editor } from '@tiptap/core'
import type { Node as PMNode } from '@tiptap/pm/model'
import { CodeBlockLowlight } from '@tiptap/extension-code-block-lowlight'
import { Collaboration } from '@tiptap/extension-collaboration'
import { Mathematics } from '@tiptap/extension-mathematics'
import { Placeholder } from '@tiptap/extensions'
import { StarterKit } from '@tiptap/starter-kit'
import { TableKit } from '@tiptap/extension-table'
import { common, createLowlight } from 'lowlight'
import { VueNodeViewRenderer } from '@tiptap/vue-3'
import { markRaw } from 'vue'
import type { WebsocketProvider } from 'y-websocket'
import type * as Y from 'yjs'
import type { Me } from '../api'
import { AiMargin } from './AiMargin'
import { AiMarker } from './AiMarker'
import { openMathPopover } from './mathPopover'
import { AiSource } from './AiSource'
import { Callout, Checklist, ChecklistItem, Clip, Mermaid, Runbook } from './Blocks'
import { CanvasBlock } from './CanvasBlock'
import { CheckinBlock } from './CheckinBlock'
import CodeBlockView from './CodeBlockView.vue'
import { FileBlock } from './FileBlock'
import { LinkCard } from './LinkCard'
import { NoteRef } from './NoteRef'
import { SearchAndReplace } from './SearchAndReplace'
import { SlashCommand } from './SlashCommand'
import { FontFamily, TextColor, TextHighlight } from './TextStyleMarks'

/** The note schema, shared by the editor and the read-only public page. */
export function noteExtensions(o: { ydoc: Y.Doc; provider: WebsocketProvider | null; docId: string; readOnly: boolean; me?: Me; editor: () => Editor | undefined
  /** The tab's fragment (editor/tabs.ts). */
  field?: string
  /** Notes the reader can open, for [[links]]. */
  notes?: () => { id: string; title: string }[] }) {
  const editMath = (kind: 'inline' | 'block') => (node: PMNode, pos: number) => {
    if (o.readOnly) return
    const ed = o.editor()
    if (!ed) return
    openMathPopover({ editor: ed, kind, pos, anchorPos: pos, initialLatex: String(node.attrs.latex ?? '') })
  }
  return [
    StarterKit.configure({ codeBlock: false, undoRedo: false }), // Collaboration brings its own CRDT-aware undo
    Collaboration.configure({ document: o.ydoc, field: o.field ?? 'default' }),
    CodeBlockLowlight.extend({ addNodeView: () => VueNodeViewRenderer(CodeBlockView) }).configure({ lowlight: createLowlight(common) }),
    TableKit.configure({ table: { resizable: true, renderWrapper: true } }),
    Checklist,
    ChecklistItem,
    Placeholder.configure({ placeholder: o.readOnly ? '' : "Type '/' for commands…" }),
    Mathematics.configure({ inlineOptions: { onClick: editMath('inline') }, blockOptions: { onClick: editMath('block') } }),
    // raw: Yjs compares types by identity, a Vue proxy breaks that
    CanvasBlock.configure({ ydoc: markRaw(o.ydoc), provider: o.provider && markRaw(o.provider), docId: o.docId, readOnly: o.readOnly, me: o.me && markRaw(o.me) }),
    CheckinBlock.configure({ docId: o.docId, readOnly: o.readOnly }),
    FileBlock.configure({ docId: o.docId, readOnly: o.readOnly }),
    LinkCard,
    NoteRef.configure({ notes: o.notes ?? (() => []) }),
    AiMargin.configure({ ydoc: markRaw(o.ydoc) }),
    AiMarker,
    AiSource,
    Callout,
    Clip,
    Runbook,
    Mermaid,
    TextColor,
    TextHighlight,
    FontFamily,
    SearchAndReplace,
    SlashCommand,
  ]
}
