<script setup lang="ts">
import { CodeBlockLowlight } from '@tiptap/extension-code-block-lowlight'
import { Mathematics } from '@tiptap/extension-mathematics'
import { TableKit } from '@tiptap/extension-table'
import { StarterKit } from '@tiptap/starter-kit'
import { EditorContent, useEditor } from '@tiptap/vue-3'
import { common, createLowlight } from 'lowlight'
import { watch } from 'vue'
import { markdownToRichHtml } from './aiChatStore'

const props = defineProps<{ markdown: string }>()
const lowlight = createLowlight(common)

const editor = useEditor({
  editable: false,
  content: markdownToRichHtml(props.markdown),
  extensions: [
    StarterKit.configure({ codeBlock: false }),
    CodeBlockLowlight.configure({ lowlight }),
    TableKit,
    Mathematics,
  ],
})

watch(
  () => props.markdown,
  (val) => {
    editor.value?.commands.setContent(markdownToRichHtml(val))
  },
)
</script>

<template>
  <EditorContent
    v-if="editor"
    :editor="editor"
    class="ai-chat-prose prose prose-sm dark:prose-invert max-w-none break-words text-[13px] leading-relaxed [&_.ProseMirror]:text-[13px] [&_.ProseMirror]:leading-relaxed [&_h1]:text-sm [&_h1]:font-semibold [&_h2]:text-[13px] [&_h2]:font-semibold [&_h3]:text-[13px] [&_p]:my-1.5 [&_ul]:my-1.5 [&_ol]:my-1.5 [&_li]:my-0.5 [&_pre]:my-2 [&_pre]:text-xs [&_.ProseMirror>*:first-child]:mt-0 [&_.ProseMirror>*:last-child]:mb-0"
  />
</template>
