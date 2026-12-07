<script setup lang="ts">
import {
  Calendar,
  Check,
  ChevronLeft,
  ChevronRight,
  ImagePlus,
  Plus,
  Send,
  Shuffle,
  Trash2,
  X,
} from '@lucide/vue'
import { NodeViewWrapper, nodeViewProps } from '@tiptap/vue-3'
import { computed, onMounted, ref, watch } from 'vue'
import { api, errorText } from '../api'
import { Button } from '@/components/ui/button'
import { uploadFile } from '../files'
import { toast } from '../ui/feedback'
import type { CheckinBlockOptions } from './CheckinBlock'

type MoodColor = 'green' | 'yellow' | 'red'
type Entry = {
  day: string
  status: 'draft' | 'published'
  mood_color: MoodColor | null
  mood_emoji: string | null
  question: string
  answer: string
  image_file_id: string | null
  published_at: string | null
}
type CheckinItem = {
  id: string
  kind: 'plan' | 'happened'
  text: string
  done: boolean
  planned_day: string
  completed_day: string | null
  position: number
}
type HistoryItem = {
  day: string
  status: 'draft' | 'published'
  mood_color: MoodColor | null
  mood_emoji: string | null
}

const MOOD_GROUPS: { color: MoodColor; label: string; border: string; emojis: string[] }[] = [
  { color: 'green', label: 'Green', border: 'border-l-emerald-500', emojis: ['😎', '😊', '😄', '🤓'] },
  { color: 'yellow', label: 'Yellow', border: 'border-l-amber-400', emojis: ['😬', '😕', '😮', '😐'] },
  { color: 'red', label: 'Red', border: 'border-l-rose-500', emojis: ['🤒', '😢', '😣', '😩'] },
]

const QUESTIONS = [
  "What's your favorite book or movie?",
  "What's one small win from today?",
  'What are you most looking forward to this week?',
  'What is something new you learned recently?',
  'If you could teleport anywhere for lunch today, where would you go?',
  'What song or album has been on repeat lately?',
  'What is a habit you want to build or drop this month?',
  'Who helped you out recently, and how?',
  'What is a problem you solved recently that felt satisfying?',
  'What is your go-to way to recharge after a busy day?',
  'What tool or shortcut saved you time this week?',
  'What is something outside of work/study you are excited about?',
]

function localToday(): string {
  const d = new Date()
  const y = d.getFullYear()
  const m = String(d.getMonth() + 1).padStart(2, '0')
  const day = String(d.getDate()).padStart(2, '0')
  return `${y}-${m}-${day}`
}

function shiftDay(iso: string, delta: number): string {
  const [y, m, d] = iso.split('-').map(Number)
  const dt = new Date(Date.UTC(y!, m! - 1, d! + delta))
  return dt.toISOString().slice(0, 10)
}

function formatDayLabel(iso: string, today: string): string {
  if (iso === today) return 'Today'
  if (iso === shiftDay(today, -1)) return 'Yesterday'
  const [y, m, d] = iso.split('-').map(Number)
  return new Date(Date.UTC(y!, m! - 1, d!)).toLocaleDateString(undefined, {
    month: 'short',
    day: 'numeric',
    year: y !== Number(today.slice(0, 4)) ? 'numeric' : undefined,
    timeZone: 'UTC',
  })
}

function seededQuestion(checkinId: string, day: string): string {
  let h = 0
  const s = `${checkinId}:${day}`
  for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) >>> 0
  return QUESTIONS[h % QUESTIONS.length]!
}

const props = defineProps(nodeViewProps)
const opts = props.extension.options as CheckinBlockOptions

// Ensure legacy/empty nodes get a stable checkinId once.
const checkinId = computed(() => {
  if (!props.node.attrs.checkinId && !opts.readOnly) {
    const id = crypto.randomUUID()
    props.updateAttributes({ checkinId: id })
    return id
  }
  return String(props.node.attrs.checkinId ?? '')
})

const today = localToday()
const currentDay = ref(today)
const loading = ref(false)
const saving = ref(false)
const uploading = ref(false)
const status = ref<'draft' | 'published'>('draft')
const moodColor = ref<MoodColor | null>(null)
const moodEmoji = ref<string | null>(null)
const question = ref('')
const answer = ref('')
const imageFileId = ref<string | null>(null)
const planItems = ref<CheckinItem[]>([])
const happenedItems = ref<CheckinItem[]>([])
const history = ref<HistoryItem[]>([])
const newPlanText = ref('')
const newHappenedText = ref('')
const addingPlan = ref(false)
const addingHappened = ref(false)
const historyOpen = ref(false)
const fileInput = ref<HTMLInputElement | null>(null)

const isToday = computed(() => currentDay.value === today)
const hasCarryOver = computed(
  () => isToday.value && planItems.value.some((i) => i.planned_day < currentDay.value && !i.done),
)
const moodDotClass = (c: MoodColor | null) =>
  c === 'green'
    ? 'bg-emerald-500'
    : c === 'yellow'
      ? 'bg-amber-400'
      : c === 'red'
        ? 'bg-rose-500'
        : 'bg-muted-foreground/40'

async function load(day = currentDay.value) {
  if (!checkinId.value || !opts.docId) return
  loading.value = true
  try {
    const res = await api<{
      entry: Entry | null
      plan_items: CheckinItem[]
      happened_items: CheckinItem[]
      history: HistoryItem[]
    }>(`/v1/checkins/${checkinId.value}?doc_id=${encodeURIComponent(opts.docId)}&day=${encodeURIComponent(day)}`)
    if (res.entry) {
      status.value = res.entry.status
      moodColor.value = res.entry.mood_color
      moodEmoji.value = res.entry.mood_emoji
      question.value = res.entry.question || seededQuestion(checkinId.value, day)
      answer.value = res.entry.answer
      imageFileId.value = res.entry.image_file_id
    } else {
      status.value = 'draft'
      moodColor.value = null
      moodEmoji.value = null
      question.value = seededQuestion(checkinId.value, day)
      answer.value = ''
      imageFileId.value = null
    }
    planItems.value = res.plan_items
    happenedItems.value = res.happened_items
    history.value = res.history
  } catch (e) {
    toast(errorText(e), 'error')
  } finally {
    loading.value = false
  }
}

async function save(publish = false) {
  if (opts.readOnly || !checkinId.value || !opts.docId) return
  saving.value = true
  try {
    const res = await api<{ entry: Entry }>(`/v1/checkins/${checkinId.value}`, {
      method: 'PUT',
      body: {
        doc_id: opts.docId,
        day: currentDay.value,
        mood_color: moodColor.value,
        mood_emoji: moodEmoji.value,
        question: question.value,
        answer: answer.value,
        image_file_id: imageFileId.value,
        publish,
      },
    })
    status.value = res.entry.status
    const idx = history.value.findIndex((h) => h.day === currentDay.value)
    const item: HistoryItem = {
      day: currentDay.value,
      status: res.entry.status,
      mood_color: res.entry.mood_color,
      mood_emoji: res.entry.mood_emoji,
    }
    if (idx >= 0) history.value[idx] = item
    else history.value = [item, ...history.value].sort((a, b) => b.day.localeCompare(a.day))
    if (publish) toast('Check-in published')
  } catch (e) {
    toast(errorText(e), 'error')
  } finally {
    saving.value = false
  }
}

function selectMood(color: MoodColor, emoji: string) {
  if (opts.readOnly) return
  moodColor.value = color
  moodEmoji.value = emoji
  void save(false)
}

function shuffleQuestion() {
  if (opts.readOnly) return
  const pool = QUESTIONS.filter((q) => q !== question.value)
  question.value = pool[Math.floor(Math.random() * pool.length)] ?? QUESTIONS[0]!
  void save(false)
}

async function addItem(kind: 'plan' | 'happened') {
  const text = (kind === 'plan' ? newPlanText.value : newHappenedText.value).trim()
  if (!text || opts.readOnly || !checkinId.value || !opts.docId) return
  if (kind === 'plan') {
    newPlanText.value = ''
    addingPlan.value = false
  } else {
    newHappenedText.value = ''
    addingHappened.value = false
  }
  try {
    await api(`/v1/checkins/${checkinId.value}/items`, {
      method: 'POST',
      body: { doc_id: opts.docId, day: currentDay.value, kind, text },
    })
    await load(currentDay.value)
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

async function toggleItem(item: CheckinItem) {
  if (opts.readOnly || !checkinId.value || !opts.docId) return
  try {
    await api(`/v1/checkins/${checkinId.value}/items/${item.id}`, {
      method: 'PATCH',
      body: { doc_id: opts.docId, day: currentDay.value, done: !item.done },
    })
    await load(currentDay.value)
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

async function deleteItem(item: CheckinItem) {
  if (opts.readOnly || !checkinId.value || !opts.docId) return
  try {
    await api(`/v1/checkins/${checkinId.value}/items/${item.id}?doc_id=${encodeURIComponent(opts.docId)}`, {
      method: 'DELETE',
    })
    await load(currentDay.value)
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

async function onPickImage(e: Event) {
  const file = (e.target as HTMLInputElement).files?.[0]
  if (!file || opts.readOnly) return
  uploading.value = true
  try {
    const info = await uploadFile(file, { doc: opts.docId })
    imageFileId.value = info.id
    await save(false)
  } catch (err) {
    toast(errorText(err), 'error')
  } finally {
    uploading.value = false
    if (fileInput.value) fileInput.value.value = ''
  }
}

function goToDay(day: string) {
  if (day > today) return
  currentDay.value = day
  historyOpen.value = false
}

watch(currentDay, (d) => void load(d))
onMounted(() => void load(currentDay.value))
</script>

<template>
  <NodeViewWrapper
    data-type="checkin"
    class="not-prose my-6 rounded-xl border bg-card text-card-foreground"
    contenteditable="false"
  >
    <!-- Header & History Navigation -->
    <div class="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-3">
      <div class="flex min-w-0 items-center gap-2">
        <input
          :value="props.node.attrs.title"
          :readonly="opts.readOnly"
          aria-label="Check-in title"
          maxlength="80"
          class="min-w-24 rounded bg-transparent px-1 text-sm font-semibold outline-none [field-sizing:content] hover:bg-accent/60 focus:bg-background focus:ring-2 focus:ring-ring/40"
          @input="props.updateAttributes({ title: ($event.target as HTMLInputElement).value })"
        />
        <span
          class="rounded-full px-2 py-0.5 text-[10px] font-semibold tracking-wide uppercase"
          :class="
            status === 'published'
              ? 'bg-emerald-500/15 text-emerald-700 dark:text-emerald-300'
              : 'bg-muted text-muted-foreground'
          "
        >
          {{ status }}
        </span>
      </div>

      <div class="relative flex items-center gap-1.5">
        <div class="flex items-center rounded-md border bg-background p-0.5">
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label="Previous day"
            title="Previous day"
            @click="goToDay(shiftDay(currentDay, -1))"
          >
            <ChevronLeft class="size-3.5" />
          </Button>
          <button
            type="button"
            class="inline-flex items-center gap-1.5 rounded px-2 py-0.5 text-xs font-medium hover:bg-accent"
            @click="historyOpen = !historyOpen"
          >
            <Calendar class="size-3 text-muted-foreground" />
            <span>{{ formatDayLabel(currentDay, today) }}</span>
          </button>
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label="Next day"
            title="Next day"
            :disabled="isToday"
            @click="goToDay(shiftDay(currentDay, 1))"
          >
            <ChevronRight class="size-3.5" />
          </Button>
        </div>

        <Button
          v-if="!isToday"
          variant="ghost"
          size="xs"
          class="h-7 px-2 text-xs text-muted-foreground hover:text-foreground"
          @click="goToDay(today)"
        >
          Today
        </Button>

        <Button
          v-if="!opts.readOnly"
          size="xs"
          :disabled="saving"
          class="h-7 gap-1 px-2.5 text-xs"
          @click="save(true)"
        >
          <Send class="size-3" />
          <span>{{ status === 'published' ? 'Republish' : 'Publish' }}</span>
        </Button>

        <!-- Point-in-time History Dropdown -->
        <div
          v-if="historyOpen"
          class="absolute top-full right-0 z-20 mt-1.5 w-60 rounded-lg border bg-popover p-1.5 text-popover-foreground shadow-lg"
        >
          <p class="px-2 py-1 text-[11px] font-medium text-muted-foreground">Check-in history</p>
          <p v-if="!history.length" class="px-2 py-2 text-xs text-muted-foreground">
            No saved check-ins yet.
          </p>
          <div class="max-h-56 space-y-0.5 overflow-y-auto">
            <button
              v-for="h in history"
              :key="h.day"
              type="button"
              class="flex w-full items-center justify-between rounded-md px-2 py-1.5 text-left text-xs hover:bg-accent"
              :class="h.day === currentDay && 'bg-accent font-medium'"
              @click="goToDay(h.day)"
            >
              <span class="flex items-center gap-2">
                <span class="size-2 rounded-full" :class="moodDotClass(h.mood_color)" />
                <span>{{ formatDayLabel(h.day, today) }}</span>
                <span v-if="h.mood_emoji">{{ h.mood_emoji }}</span>
              </span>
              <span class="text-[10px] uppercase text-muted-foreground">{{ h.status }}</span>
            </button>
          </div>
        </div>
      </div>
    </div>

    <div class="space-y-4 p-4" :class="loading && 'opacity-60'">
      <!-- Mood Section -->
      <div class="rounded-lg border bg-background/50 p-3">
        <p class="mb-2.5 text-xs font-semibold">How do you feel today?</p>
        <div class="grid gap-2 sm:grid-cols-3">
          <div
            v-for="g in MOOD_GROUPS"
            :key="g.color"
            class="rounded-md border border-l-4 bg-background px-2.5 py-2"
            :class="g.border"
          >
            <p class="mb-1.5 text-[11px] font-medium text-muted-foreground">{{ g.label }}</p>
            <div class="flex flex-wrap gap-1">
              <button
                v-for="em in g.emojis"
                :key="em"
                type="button"
                :disabled="opts.readOnly"
                class="grid size-7 place-items-center rounded-md text-base transition-transform hover:scale-110 hover:bg-accent"
                :class="moodColor === g.color && moodEmoji === em && 'bg-accent ring-2 ring-ring'"
                @click="selectMood(g.color, em)"
              >
                {{ em }}
              </button>
            </div>
          </div>
        </div>
      </div>

      <!-- Carry-over hint -->
      <div
        v-if="hasCarryOver"
        class="rounded-lg border border-ai-300/60 bg-ai-50/70 px-3 py-2 text-xs text-ai-700 dark:border-ai-700/50 dark:bg-ai-700/20 dark:text-ai-300"
      >
        Unfinished items from your last check-in carried over below. Check off what you completed to move it to What happened.
      </div>

      <!-- Plan -->
      <div class="space-y-2">
        <p class="text-xs font-semibold">Plan</p>
        <div class="space-y-1">
          <div
            v-for="item in planItems"
            :key="item.id"
            class="group flex items-center justify-between gap-2 rounded-md px-2 py-1 text-sm hover:bg-accent/50"
          >
            <label class="flex min-w-0 flex-1 cursor-pointer items-center gap-2.5">
              <input
                type="checkbox"
                :checked="item.done"
                :disabled="opts.readOnly"
                class="size-4 rounded border-input accent-primary"
                @change="toggleItem(item)"
              />
              <span class="truncate" :class="item.done && 'text-muted-foreground line-through'">
                {{ item.text }}
              </span>
              <span
                v-if="item.planned_day < currentDay"
                class="shrink-0 rounded bg-muted px-1.5 py-0.5 text-[10px] text-muted-foreground"
              >
                from {{ formatDayLabel(item.planned_day, today) }}
              </span>
            </label>
            <button
              v-if="!opts.readOnly"
              type="button"
              aria-label="Remove item"
              class="opacity-0 text-muted-foreground hover:text-destructive group-hover:opacity-100"
              @click="deleteItem(item)"
            >
              <Trash2 class="size-3.5" />
            </button>
          </div>
        </div>

        <form v-if="addingPlan" class="flex items-center gap-1.5" @submit.prevent="addItem('plan')">
          <input
            v-model="newPlanText"
            type="text"
            placeholder="Add a task for today…"
            class="h-8 flex-1 rounded-md border bg-background px-2.5 text-sm outline-none focus:ring-2 focus:ring-ring/40"
            autofocus
            @keydown.escape="addingPlan = false"
          />
          <Button type="submit" size="xs" class="h-8 px-2.5">Add</Button>
          <Button type="button" variant="ghost" size="icon-xs" class="size-8" @click="addingPlan = false">
            <X class="size-3.5" />
          </Button>
        </form>
        <button
          v-else-if="!opts.readOnly"
          type="button"
          class="inline-flex items-center gap-1.5 text-xs font-medium text-ai-600 hover:text-ai-700 dark:text-ai-300"
          @click="addingPlan = true"
        >
          <Plus class="size-3.5" />
          <span>Add item</span>
        </button>
      </div>

      <!-- What happened -->
      <div class="space-y-2">
        <p class="text-xs font-semibold">What happened</p>
        <div class="space-y-1">
          <div
            v-for="item in happenedItems"
            :key="item.id"
            class="group flex items-center justify-between gap-2 rounded-md px-2 py-1 text-sm hover:bg-accent/50"
          >
            <div class="flex min-w-0 flex-1 items-center gap-2.5">
              <span class="grid size-4 shrink-0 place-items-center rounded-full bg-emerald-500/20 text-emerald-600 dark:text-emerald-300">
                <Check class="size-3" />
              </span>
              <span class="truncate">{{ item.text }}</span>
            </div>
            <button
              v-if="!opts.readOnly"
              type="button"
              aria-label="Remove item"
              class="opacity-0 text-muted-foreground hover:text-destructive group-hover:opacity-100"
              @click="deleteItem(item)"
            >
              <Trash2 class="size-3.5" />
            </button>
          </div>
        </div>

        <form v-if="addingHappened" class="flex items-center gap-1.5" @submit.prevent="addItem('happened')">
          <input
            v-model="newHappenedText"
            type="text"
            placeholder="Record something that happened…"
            class="h-8 flex-1 rounded-md border bg-background px-2.5 text-sm outline-none focus:ring-2 focus:ring-ring/40"
            autofocus
            @keydown.escape="addingHappened = false"
          />
          <Button type="submit" size="xs" class="h-8 px-2.5">Add</Button>
          <Button type="button" variant="ghost" size="icon-xs" class="size-8" @click="addingHappened = false">
            <X class="size-3.5" />
          </Button>
        </form>
        <button
          v-else-if="!opts.readOnly"
          type="button"
          class="inline-flex items-center gap-1.5 text-xs font-medium text-muted-foreground hover:text-foreground"
          @click="addingHappened = true"
        >
          <Plus class="size-3.5" />
          <span>Add highlight</span>
        </button>
      </div>

      <!-- Random Question -->
      <div class="space-y-2 rounded-lg border bg-background/50 p-3">
        <div class="flex items-start justify-between gap-2">
          <div>
            <p class="text-[11px] text-muted-foreground">Daily reflection</p>
            <p class="text-sm font-medium">{{ question }}</p>
          </div>
          <Button
            v-if="!opts.readOnly"
            variant="ghost"
            size="xs"
            class="h-7 shrink-0 gap-1 px-2 text-xs text-muted-foreground hover:text-foreground"
            title="Pick another random question"
            @click="shuffleQuestion"
          >
            <Shuffle class="size-3" />
            <span>Shuffle</span>
          </Button>
        </div>

        <textarea
          v-model="answer"
          :readonly="opts.readOnly"
          rows="2"
          placeholder="Write your thoughts…"
          class="w-full resize-y rounded-md border bg-background px-3 py-2 text-sm outline-none focus:ring-2 focus:ring-ring/40"
          @blur="save(false)"
        />

        <div v-if="imageFileId" class="relative inline-block">
          <img
            :src="`/v1/files/${imageFileId}`"
            alt="Check-in attachment"
            class="max-h-40 rounded-md border object-cover"
          />
          <button
            v-if="!opts.readOnly"
            type="button"
            aria-label="Remove image"
            class="absolute top-1.5 right-1.5 grid size-6 place-items-center rounded-full bg-background/90 text-foreground border hover:text-destructive"
            @click="imageFileId = null; save(false)"
          >
            <X class="size-3.5" />
          </button>
        </div>

        <div v-if="!opts.readOnly" class="flex items-center justify-between">
          <input ref="fileInput" type="file" accept="image/*" class="hidden" @change="onPickImage" />
          <button
            type="button"
            :disabled="uploading"
            class="inline-flex items-center gap-1.5 text-xs font-medium text-ai-600 hover:text-ai-700 disabled:opacity-50 dark:text-ai-300"
            @click="fileInput?.click()"
          >
            <ImagePlus class="size-3.5" />
            <span>{{ uploading ? 'Uploading…' : 'Attach an image' }}</span>
          </button>
        </div>
      </div>
    </div>
  </NodeViewWrapper>
</template>
