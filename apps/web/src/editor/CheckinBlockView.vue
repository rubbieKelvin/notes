<script setup lang="ts">
import {
  Calendar,
  Check,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  CircleDashed,
  ImagePlus,
  Plus,
  Send,
  Shuffle,
  Smile,
  Trash2,
  X,
} from '@lucide/vue'
import { NodeViewWrapper, nodeViewProps } from '@tiptap/vue-3'
import { computed, onMounted, ref, watch } from 'vue'
import { api, errorText } from '../api'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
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

const MOOD_GROUPS: { color: MoodColor; label: string; dot: string; emojis: string[] }[] = [
  { color: 'green', label: 'Green', dot: 'bg-emerald-500', emojis: ['😎', '😊', '😄', '🤓'] },
  { color: 'yellow', label: 'Yellow', dot: 'bg-amber-400', emojis: ['😬', '😕', '😮', '😐'] },
  { color: 'red', label: 'Red', dot: 'bg-rose-500', emojis: ['🤒', '😢', '😣', '😩'] },
]

const QUESTIONS = [
  // Reflection & focus
  "What's one small win from today?",
  'What is the single most important thing to finish today?',
  'What gave you the most energy today?',
  'What drained your energy today, and how could you avoid it tomorrow?',
  'What is one thing you are grateful for right now?',
  'What is a problem you solved recently that felt satisfying?',
  'What did you change your mind about recently?',
  'What is something you overcomplicated this week that could be simpler?',
  'If you could only accomplish one task today, which one makes the biggest difference?',
  'What is a lesson you learned the hard way recently?',
  'What is something you are putting off that would take under 15 minutes?',
  'What made you smile or laugh today?',
  'What is a habit you want to build or drop this month?',
  'Who helped you out recently, and how?',
  'Who could you encourage or thank today?',
  'What is one boundary you want to protect this week?',
  'What are you most looking forward to this week?',
  'What is something you need to say "no" to right now?',
  'How well did your day match your priorities?',
  'What would make tomorrow feel like a great day?',

  // Learning & craft
  'What is something new you learned recently?',
  'What tool, shortcut, or workflow saved you time this week?',
  'What is a skill you are currently practicing or sharpening?',
  'What is a concept you finally understood clearly recently?',
  'What book, article, or paper are you reading right now?',
  'What is a piece of advice you keep coming back to?',
  'What is a mistake that taught you something useful?',
  'What project or idea are you most curious about exploring next?',
  'If you had an uninterrupted afternoon to tinker, what would you build or study?',
  'What is a question you have been mulling over lately?',

  // Recharge & personal
  'What is your go-to way to recharge after a busy day?',
  'How did you sleep last night, and how is your energy holding up?',
  'What did you do today just for fun or relaxation?',
  'What is a meal or snack you have been craving lately?',
  'What song, album, or playlist has been on repeat lately?',
  "What's your favorite book or movie?",
  'What show or podcast are you currently hooked on?',
  'What is something outside of work or study you are excited about?',
  'What is your favorite time of day, and why?',
  'What is a small comfort that always improves your mood?',

  // Lighthearted & creative
  'If you could teleport anywhere for lunch today, where would you go?',
  'If you could instantly master any instrument or language, which one?',
  'What is a place you have visited that you would love to return to?',
  'What is an underrated hobby everyone should try at least once?',
  'If you had to teach a 30-minute class on any topic, what would it be?',
  'What is a childhood favorite food you still enjoy?',
  'Morning person or night owl, and when do you do your best thinking?',
  'What is the best purchase under $50 you made this year?',
  'If you could add one extra hour to every day, how would you spend it?',
  'What is a tiny detail in everyday life you appreciate?',
  'Rainy day indoors or sunny day outdoors: what is your ideal weekend?',
  'What is a city or country at the top of your travel list?',
  'What is a movie or book you wish you could experience again for the first time?',
  'Coffee, tea, or something else to start the day?',
  'What is a random fact you find surprisingly interesting?',
  'What is a tradition (personal or family) you really enjoy?',
  'If you could shadow any profession for a day, which would you pick?',
  'What is a photo you took recently that you really like?',
  'What is something you used to dislike that you now enjoy?',
  'What is one word that describes how today feels so far?',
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
const moodOpen = ref(false)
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
const canEditEntry = computed(() => !opts.readOnly && isToday.value && status.value !== 'published')
const canTogglePlan = computed(() => !opts.readOnly && isToday.value)
const hasCarryOver = computed(
  () => canEditEntry.value && planItems.value.some((i) => i.planned_day < currentDay.value && !i.done),
)

const moodDotClass = (c: MoodColor | null) =>
  c === 'green'
    ? 'bg-emerald-500'
    : c === 'yellow'
      ? 'bg-amber-400'
      : c === 'red'
        ? 'bg-rose-500'
        : 'bg-muted-foreground/40'

const moodRingClass = (c: MoodColor | null) =>
  c === 'green'
    ? 'ring-2 ring-emerald-500/60 bg-emerald-500/10'
    : c === 'yellow'
      ? 'ring-2 ring-amber-400/60 bg-amber-400/10'
      : c === 'red'
        ? 'ring-2 ring-rose-500/60 bg-rose-500/10'
        : 'border border-dashed'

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
    addingPlan.value = false
    addingHappened.value = false
    moodOpen.value = false
  } catch (e) {
    toast(errorText(e), 'error')
  } finally {
    loading.value = false
  }
}

async function save(publish = false) {
  if (!canEditEntry.value || !checkinId.value || !opts.docId) return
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
    if (publish) {
      addingPlan.value = false
      addingHappened.value = false
      moodOpen.value = false
      toast('Check-in published')
    }
  } catch (e) {
    toast(errorText(e), 'error')
  } finally {
    saving.value = false
  }
}

function selectMood(color: MoodColor, emoji: string) {
  if (!canEditEntry.value) return
  moodColor.value = color
  moodEmoji.value = emoji
  moodOpen.value = false
  void save(false)
}

function shuffleQuestion() {
  if (!canEditEntry.value) return
  const pool = QUESTIONS.filter((q) => q !== question.value)
  question.value = pool[Math.floor(Math.random() * pool.length)] ?? QUESTIONS[0]!
  void save(false)
}

async function addItem(kind: 'plan' | 'happened') {
  const text = (kind === 'plan' ? newPlanText.value : newHappenedText.value).trim()
  if (!text || !canEditEntry.value || !checkinId.value || !opts.docId) return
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
  if (!canTogglePlan.value || !checkinId.value || !opts.docId) return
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
  if (!canEditEntry.value || !checkinId.value || !opts.docId) return
  try {
    await api(
      `/v1/checkins/${checkinId.value}/items/${item.id}?doc_id=${encodeURIComponent(opts.docId)}&day=${encodeURIComponent(currentDay.value)}`,
      { method: 'DELETE' },
    )
    await load(currentDay.value)
  } catch (e) {
    toast(errorText(e), 'error')
  }
}

async function onPickImage(e: Event) {
  const file = (e.target as HTMLInputElement).files?.[0]
  if (!file || !canEditEntry.value) return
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
    <!-- Header, Mood Picker, History Navigator -->
    <div class="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-2.5">
      <div class="flex min-w-0 items-center gap-2">
        <div
          class="inline-flex shrink-0 items-center gap-1 rounded-full border px-1.5 py-0.5"
          :class="
            status === 'published'
              ? 'border-emerald-500/30 bg-emerald-500/10'
              : 'bg-background'
          "
        >
          <span
            class="grid size-5 place-items-center"
            :title="status === 'published' ? 'Published' : 'Draft'"
            :aria-label="status === 'published' ? 'Published' : 'Draft'"
          >
            <CheckCircle2 v-if="status === 'published'" class="size-3.5 text-emerald-600 dark:text-emerald-400" />
            <CircleDashed v-else class="size-3.5 text-muted-foreground" />
          </span>

          <Popover v-if="canEditEntry" v-model:open="moodOpen">
            <PopoverTrigger as-child>
              <button
                type="button"
                aria-label="Pick mood"
                title="Pick mood"
                class="grid size-6 place-items-center rounded-full text-sm transition-colors hover:bg-accent"
                :class="moodRingClass(moodColor)"
              >
                <span v-if="moodEmoji">{{ moodEmoji }}</span>
                <Smile v-else class="size-3.5 text-muted-foreground" />
              </button>
            </PopoverTrigger>
            <PopoverContent align="start" class="w-64 p-2.5">
              <div class="space-y-2">
                <div v-for="g in MOOD_GROUPS" :key="g.color" class="flex items-center justify-between gap-2">
                  <span class="flex items-center gap-1.5 text-[11px] font-medium text-muted-foreground">
                    <span class="size-2 rounded-full" :class="g.dot" />
                    {{ g.label }}
                  </span>
                  <div class="flex gap-1">
                    <button
                      v-for="em in g.emojis"
                      :key="em"
                      type="button"
                      class="grid size-7 place-items-center rounded-md text-base transition-transform hover:scale-110 hover:bg-accent"
                      :class="moodColor === g.color && moodEmoji === em && 'bg-accent ring-2 ring-ring'"
                      @click="selectMood(g.color, em)"
                    >
                      {{ em }}
                    </button>
                  </div>
                </div>
              </div>
            </PopoverContent>
          </Popover>
          <span
            v-else-if="moodEmoji"
            class="grid size-6 place-items-center rounded-full text-sm"
            :class="moodRingClass(moodColor)"
            :title="moodColor ?? undefined"
          >
            {{ moodEmoji }}
          </span>
        </div>

        <input
          :value="props.node.attrs.title"
          :readonly="!canEditEntry"
          aria-label="Check-in title"
          maxlength="80"
          class="min-w-20 rounded bg-transparent px-1 text-sm font-semibold outline-none [field-sizing:content] hover:bg-accent/60 focus:bg-background focus:ring-2 focus:ring-ring/40"
          @input="props.updateAttributes({ title: ($event.target as HTMLInputElement).value })"
        />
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
          v-if="canEditEntry"
          size="xs"
          :disabled="saving"
          class="h-7 gap-1 px-2.5 text-xs"
          @click="save(true)"
        >
          <Send class="size-3" />
          <span>Publish</span>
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

    <div class="space-y-3 px-4 py-3" :class="loading && 'opacity-60'">
      <!-- Carry-over hint -->
      <div
        v-if="hasCarryOver"
        class="rounded-md border border-ai-300/60 bg-ai-50/70 px-2.5 py-1.5 text-xs text-ai-700 dark:border-ai-700/50 dark:bg-ai-700/20 dark:text-ai-300"
      >
        Unfinished items from your last check-in carried over below.
      </div>

      <!-- Plan -->
      <div v-if="canEditEntry || planItems.length" class="space-y-1.5">
        <p class="text-[11px] font-semibold uppercase tracking-wide text-muted-foreground">Plan</p>
        <div class="space-y-0.5">
          <div
            v-for="item in planItems"
            :key="item.id"
            class="group flex items-center justify-between gap-2 rounded-md px-1.5 py-0.5 text-sm hover:bg-accent/40"
          >
            <label
              class="flex min-w-0 flex-1 items-center gap-2"
              :class="canTogglePlan ? 'cursor-pointer' : 'cursor-default'"
            >
              <input
                type="checkbox"
                :checked="item.done"
                :disabled="!canTogglePlan"
                class="size-3.5 rounded border-input accent-primary"
                @change="toggleItem(item)"
              />
              <span class="truncate" :class="item.done && 'text-muted-foreground line-through'">
                {{ item.text }}
              </span>
              <span
                v-if="item.planned_day < currentDay"
                class="shrink-0 rounded bg-muted px-1.5 py-px text-[10px] text-muted-foreground"
              >
                from {{ formatDayLabel(item.planned_day, today) }}
              </span>
            </label>
            <button
              v-if="canEditEntry"
              type="button"
              aria-label="Remove item"
              class="opacity-0 text-muted-foreground hover:text-destructive group-hover:opacity-100"
              @click="deleteItem(item)"
            >
              <Trash2 class="size-3.5" />
            </button>
          </div>
        </div>

        <form v-if="canEditEntry && addingPlan" class="flex items-center gap-1.5 pt-1" @submit.prevent="addItem('plan')">
          <input
            v-model="newPlanText"
            type="text"
            placeholder="Add a task for today…"
            class="h-7 flex-1 rounded-md border bg-background px-2.5 text-xs outline-none focus:ring-2 focus:ring-ring/40"
            autofocus
            @keydown.escape="addingPlan = false"
          />
          <Button type="submit" size="xs" class="h-7 px-2.5 text-xs">Add</Button>
          <Button type="button" variant="ghost" size="icon-xs" class="size-7" @click="addingPlan = false">
            <X class="size-3.5" />
          </Button>
        </form>
        <button
          v-else-if="canEditEntry"
          type="button"
          class="inline-flex items-center gap-1 text-xs font-medium text-ai-600 hover:text-ai-700 dark:text-ai-300"
          @click="addingPlan = true"
        >
          <Plus class="size-3.5" />
          <span>Add item</span>
        </button>
      </div>

      <!-- What happened -->
      <div v-if="canEditEntry || happenedItems.length" class="space-y-1.5">
        <p class="text-[11px] font-semibold uppercase tracking-wide text-muted-foreground">What happened</p>
        <div class="space-y-0.5">
          <div
            v-for="item in happenedItems"
            :key="item.id"
            class="group flex items-center justify-between gap-2 rounded-md px-1.5 py-0.5 text-sm hover:bg-accent/40"
          >
            <div class="flex min-w-0 flex-1 items-center gap-2">
              <span class="grid size-3.5 shrink-0 place-items-center rounded-full bg-emerald-500/20 text-emerald-600 dark:text-emerald-300">
                <Check class="size-2.5" />
              </span>
              <span class="truncate">{{ item.text }}</span>
            </div>
            <button
              v-if="canEditEntry"
              type="button"
              aria-label="Remove item"
              class="opacity-0 text-muted-foreground hover:text-destructive group-hover:opacity-100"
              @click="deleteItem(item)"
            >
              <Trash2 class="size-3.5" />
            </button>
          </div>
        </div>

        <form v-if="canEditEntry && addingHappened" class="flex items-center gap-1.5 pt-1" @submit.prevent="addItem('happened')">
          <input
            v-model="newHappenedText"
            type="text"
            placeholder="Record something that happened…"
            class="h-7 flex-1 rounded-md border bg-background px-2.5 text-xs outline-none focus:ring-2 focus:ring-ring/40"
            autofocus
            @keydown.escape="addingHappened = false"
          />
          <Button type="submit" size="xs" class="h-7 px-2.5 text-xs">Add</Button>
          <Button type="button" variant="ghost" size="icon-xs" class="size-7" @click="addingHappened = false">
            <X class="size-3.5" />
          </Button>
        </form>
        <button
          v-else-if="canEditEntry"
          type="button"
          class="inline-flex items-center gap-1 text-xs font-medium text-muted-foreground hover:text-foreground"
          @click="addingHappened = true"
        >
          <Plus class="size-3.5" />
          <span>Add highlight</span>
        </button>
      </div>

      <!-- Daily reflection (separated by a stroke border, no card box) -->
      <div class="space-y-2 border-t pt-3">
        <div class="flex items-start justify-between gap-2">
          <p class="text-xs font-medium">{{ question }}</p>
          <Button
            v-if="canEditEntry"
            variant="ghost"
            size="xs"
            class="h-6 shrink-0 gap-1 px-1.5 text-[11px] text-muted-foreground hover:text-foreground"
            title="Pick another random question"
            @click="shuffleQuestion"
          >
            <Shuffle class="size-3" />
            <span>Shuffle</span>
          </Button>
        </div>

        <template v-if="canEditEntry">
          <textarea
            v-model="answer"
            rows="2"
            placeholder="Write your thoughts…"
            class="w-full resize-y rounded-md border bg-background px-2.5 py-1.5 text-sm outline-none focus:ring-2 focus:ring-ring/40"
            @blur="save(false)"
          />
          <div v-if="imageFileId" class="relative inline-block">
            <img
              :src="`/v1/files/${imageFileId}`"
              alt="Check-in attachment"
              class="max-h-36 rounded-md border object-cover"
            />
            <button
              type="button"
              aria-label="Remove image"
              class="absolute top-1.5 right-1.5 grid size-6 place-items-center rounded-full border bg-background/90 text-foreground hover:text-destructive"
              @click="imageFileId = null; save(false)"
            >
              <X class="size-3.5" />
            </button>
          </div>
          <div>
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
        </template>

        <template v-else>
          <p v-if="answer" class="whitespace-pre-wrap text-sm text-foreground/90">{{ answer }}</p>
          <p v-else class="text-xs italic text-muted-foreground">No reflection recorded.</p>
          <img
            v-if="imageFileId"
            :src="`/v1/files/${imageFileId}`"
            alt="Check-in attachment"
            class="max-h-40 rounded-md border object-cover"
          />
        </template>
      </div>
    </div>
  </NodeViewWrapper>
</template>
