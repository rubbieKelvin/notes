<script setup lang="ts">
import { CodeBlockLowlight } from '@tiptap/extension-code-block-lowlight'
import { Mathematics } from '@tiptap/extension-mathematics'
import { TableKit } from '@tiptap/extension-table'
import { StarterKit } from '@tiptap/starter-kit'
import { EditorContent, useEditor } from '@tiptap/vue-3'
import { common, createLowlight } from 'lowlight'
import { marked } from 'marked'
import { watch } from 'vue'

const props = defineProps<{ markdown: string }>()
const lowlight = createLowlight(common)

function toHtml(md: string) {
  return marked.parse(md || '', { async: false, breaks: true }) as string
}

const editor = useEditor({
  editable: false,
  content: toHtml(props.markdown),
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
    editor.value?.commands.setContent(toHtml(val))
  },
)
</script>

<template>
  <EditorContent
    v-if="editor"
    :editor="editor"
    class="ai-chat-prose prose prose-xs dark:prose-invert max-w-none break-words [&>*:first-child]:mt-0 [&>*:last-child]:mb-0"
  />
</template>
