import { localBox, pageBounds, union, type Shapes } from './geometry'
import type { Store } from './store'
import { COLORS, type Box, type End, type Pt, type Shape, type ShapeType } from './types'

const ALLOWED_COLORS = new Set<string>(COLORS.map((c) => c.value))
const VALID_TYPES = new Set<ShapeType>(['draw', 'rect', 'ellipse', 'line', 'arrow', 'text', 'math', 'frame', 'note'])

export type DiagramNodeSpec = {
  id: string
  label: string
  type?: 'rect' | 'ellipse' | 'math' | 'note'
  color?: string
  fill?: boolean
}

export type DiagramEdgeSpec = {
  from: string
  to: string
  label?: string
  color?: string
}

export type CanvasOp =
  | { op: 'create'; shape: Partial<Shape> & { type: ShapeType } }
  | { op: 'update'; id: string; patch: Partial<Shape> }
  | { op: 'remove'; ids: string[] }
  | { op: 'diagram'; direction?: 'TB' | 'LR'; origin?: Pt; nodes: DiagramNodeSpec[]; edges?: DiagramEdgeSpec[] }
  | { op: 'sketch'; x: number; y: number; path: string; color?: string; size?: number }

const pickColor = (c?: string) => (c && ALLOWED_COLORS.has(c) ? c : '#171717')

/** Compact scene representation for text-only AI models (omits raw draw point arrays and image data URLs). */
export function serializeScene(shapes: Shapes, selectionIds: Set<string>, _viewport: Box) {
  const list = [...shapes.values()]
  const prioritized = [
    ...list.filter((s) => selectionIds.has(s.id)),
    ...list.filter((s) => !selectionIds.has(s.id)),
  ].slice(0, 120)

  return prioritized.map((s) => {
    const b = localBox(s, shapes)
    const base: Record<string, unknown> = {
      id: s.id,
      type: s.type,
      x: Math.round(b.x),
      y: Math.round(b.y),
      w: Math.round(b.w),
      h: Math.round(b.h),
    }
    if (s.color) base.color = s.color
    if (s.fill) base.fill = true
    if (s.text) base.text = s.text
    if (s.latex) base.latex = s.latex
    if (s.name) base.name = s.name
    if (s.start) base.start = s.start
    if (s.end) base.end = s.end
    if (s.type === 'draw') base.strokePoints = Math.floor((s.points?.length ?? 0) / 3)
    if (selectionIds.has(s.id)) base.selected = true
    return base
  })
}

/** Samples an SVG path string (M, L, H, V, Q, T, C, S, Z) into flat [x, y, pressure, ...] relative to its top-left. */
export function sampleSvgPath(d: string, step = 6): { dx: number; dy: number; points: number[] } {
  const tokens = d.match(/[a-zA-Z]|[-+]?(?:\d*\.\d+|\d+)(?:[eE][-+]?\d+)?/g) ?? []
  let i = 0
  let cmd = 'M'
  let cx = 0
  let cy = 0
  let sx = 0
  let sy = 0
  let lastQCtrl: Pt | null = null
  let lastCCtrl: Pt | null = null
  const pts: Pt[] = []

  const num = () => Number(tokens[i++] ?? 0)
  const isCmd = (t?: string) => !!t && /^[a-zA-Z]$/.test(t)
  const pushPt = (x: number, y: number) => {
    const prev = pts[pts.length - 1]
    if (!prev || Math.hypot(x - prev.x, y - prev.y) >= 1.5) pts.push({ x, y })
  }
  const sampleLine = (x1: number, y1: number, x2: number, y2: number) => {
    const dist = Math.hypot(x2 - x1, y2 - y1)
    const n = Math.max(1, Math.ceil(dist / step))
    for (let k = 1; k <= n; k++) {
      const t = k / n
      pushPt(x1 + (x2 - x1) * t, y1 + (y2 - y1) * t)
    }
  }
  const sampleQuad = (x0: number, y0: number, x1: number, y1: number, x2: number, y2: number) => {
    const est = Math.hypot(x1 - x0, y1 - y0) + Math.hypot(x2 - x1, y2 - y1)
    const n = Math.max(4, Math.ceil(est / step))
    for (let k = 1; k <= n; k++) {
      const t = k / n
      const mt = 1 - t
      pushPt(mt * mt * x0 + 2 * mt * t * x1 + t * t * x2, mt * mt * y0 + 2 * mt * t * y1 + t * t * y2)
    }
  }
  const sampleCubic = (x0: number, y0: number, x1: number, y1: number, x2: number, y2: number, x3: number, y3: number) => {
    const est = Math.hypot(x1 - x0, y1 - y0) + Math.hypot(x2 - x1, y2 - y1) + Math.hypot(x3 - x2, y3 - y2)
    const n = Math.max(6, Math.ceil(est / step))
    for (let k = 1; k <= n; k++) {
      const t = k / n
      const mt = 1 - t
      pushPt(
        mt * mt * mt * x0 + 3 * mt * mt * t * x1 + 3 * mt * t * t * x2 + t * t * t * x3,
        mt * mt * mt * y0 + 3 * mt * mt * t * y1 + 3 * mt * t * t * y2 + t * t * t * y3,
      )
    }
  }

  while (i < tokens.length) {
    if (isCmd(tokens[i])) {
      cmd = tokens[i++]!
      if (cmd === 'Z' || cmd === 'z') {
        sampleLine(cx, cy, sx, sy)
        cx = sx
        cy = sy
        lastQCtrl = null
        lastCCtrl = null
        continue
      }
    }
    const rel = cmd === cmd.toLowerCase()
    const upper = cmd.toUpperCase()
    if (upper === 'M') {
      const x = num() + (rel ? cx : 0)
      const y = num() + (rel ? cy : 0)
      cx = sx = x
      cy = sy = y
      pushPt(x, y)
      cmd = rel ? 'l' : 'L'
      lastQCtrl = null
      lastCCtrl = null
    } else if (upper === 'L') {
      const x = num() + (rel ? cx : 0)
      const y = num() + (rel ? cy : 0)
      sampleLine(cx, cy, x, y)
      cx = x
      cy = y
      lastQCtrl = null
      lastCCtrl = null
    } else if (upper === 'H') {
      const x = num() + (rel ? cx : 0)
      sampleLine(cx, cy, x, cy)
      cx = x
      lastQCtrl = null
      lastCCtrl = null
    } else if (upper === 'V') {
      const y = num() + (rel ? cy : 0)
      sampleLine(cx, cy, cx, y)
      cy = y
      lastQCtrl = null
      lastCCtrl = null
    } else if (upper === 'Q') {
      const x1 = num() + (rel ? cx : 0)
      const y1 = num() + (rel ? cy : 0)
      const x = num() + (rel ? cx : 0)
      const y = num() + (rel ? cy : 0)
      sampleQuad(cx, cy, x1, y1, x, y)
      lastQCtrl = { x: x1, y: y1 }
      lastCCtrl = null
      cx = x
      cy = y
    } else if (upper === 'T') {
      const x1: number = lastQCtrl ? 2 * cx - lastQCtrl.x : cx
      const y1: number = lastQCtrl ? 2 * cy - lastQCtrl.y : cy
      const x = num() + (rel ? cx : 0)
      const y = num() + (rel ? cy : 0)
      sampleQuad(cx, cy, x1, y1, x, y)
      lastQCtrl = { x: x1, y: y1 }
      lastCCtrl = null
      cx = x
      cy = y
    } else if (upper === 'C') {
      const x1 = num() + (rel ? cx : 0)
      const y1 = num() + (rel ? cy : 0)
      const x2 = num() + (rel ? cx : 0)
      const y2 = num() + (rel ? cy : 0)
      const x = num() + (rel ? cx : 0)
      const y = num() + (rel ? cy : 0)
      sampleCubic(cx, cy, x1, y1, x2, y2, x, y)
      lastCCtrl = { x: x2, y: y2 }
      lastQCtrl = null
      cx = x
      cy = y
    } else if (upper === 'S') {
      const x1: number = lastCCtrl ? 2 * cx - lastCCtrl.x : cx
      const y1: number = lastCCtrl ? 2 * cy - lastCCtrl.y : cy
      const x2 = num() + (rel ? cx : 0)
      const y2 = num() + (rel ? cy : 0)
      const x = num() + (rel ? cx : 0)
      const y = num() + (rel ? cy : 0)
      sampleCubic(cx, cy, x1, y1, x2, y2, x, y)
      lastCCtrl = { x: x2, y: y2 }
      lastQCtrl = null
      cx = x
      cy = y
    } else {
      i++
    }
  }

  if (pts.length === 0) return { dx: 0, dy: 0, points: [] }
  const minX = Math.min(...pts.map((p) => p.x))
  const minY = Math.min(...pts.map((p) => p.y))
  const flat: number[] = []
  for (let idx = 0; idx < pts.length; idx++) {
    const t = pts.length > 1 ? idx / (pts.length - 1) : 0.5
    const pressure = 0.4 + 0.35 * Math.sin(Math.PI * t)
    flat.push(pts[idx]!.x - minX, pts[idx]!.y - minY, Number(pressure.toFixed(2)))
  }
  return { dx: minX, dy: minY, points: flat }
}

/** Deterministic layered layout for node/edge diagram specs into native editable shapes + bound arrows. */
export function layoutDiagram(
  op: Extract<CanvasOp, { op: 'diagram' }>,
  viewport: Box,
  startIndex: number,
): Shape[] {
  const nodes = op.nodes ?? []
  if (!nodes.length) return []
  const edges = op.edges ?? []
  const dir = op.direction === 'LR' ? 'LR' : 'TB'

  const byId = new Map(nodes.map((n) => [n.id, n]))
  const out = new Map<string, string[]>(nodes.map((n) => [n.id, []]))
  const indeg = new Map<string, number>(nodes.map((n) => [n.id, 0]))
  for (const e of edges) {
    if (!byId.has(e.from) || !byId.has(e.to) || e.from === e.to) continue
    out.get(e.from)!.push(e.to)
    indeg.set(e.to, (indeg.get(e.to) ?? 0) + 1)
  }

  const layer = new Map<string, number>(nodes.map((n) => [n.id, 0]))
  const q = nodes.filter((n) => (indeg.get(n.id) ?? 0) === 0).map((n) => n.id)
  const visited = new Set<string>()
  while (q.length) {
    const u = q.shift()!
    visited.add(u)
    for (const v of out.get(u) ?? []) {
      layer.set(v, Math.max(layer.get(v) ?? 0, (layer.get(u) ?? 0) + 1))
      const d = (indeg.get(v) ?? 1) - 1
      indeg.set(v, d)
      if (d === 0) q.push(v)
    }
  }
  // Cycle fallback: place any unvisited nodes after the max layer.
  let fallbackLayer = Math.max(0, ...layer.values()) + (visited.size < nodes.length ? 1 : 0)
  for (const n of nodes) {
    if (!visited.has(n.id)) layer.set(n.id, fallbackLayer++)
  }

  const layers = new Map<number, DiagramNodeSpec[]>()
  for (const n of nodes) {
    const l = layer.get(n.id) ?? 0
    const bucket = layers.get(l) ?? []
    bucket.push(n)
    layers.set(l, bucket)
  }

  const sizeOf = (n: DiagramNodeSpec) => {
    const len = (n.label ?? '').length
    return {
      w: Math.min(260, Math.max(128, len * 8 + 44)),
      h: n.type === 'math' ? 76 : 58,
    }
  }

  const GAP = 72
  const layerKeys = [...layers.keys()].sort((a, b) => a - b)
  const boxMap = new Map<string, Box>()
  let cursorMain = 0

  for (const k of layerKeys) {
    const group = layers.get(k)!
    const sizes = group.map(sizeOf)
    const maxMain = Math.max(...sizes.map((s) => (dir === 'TB' ? s.h : s.w)))
    const totalCross = sizes.reduce((acc, s) => acc + (dir === 'TB' ? s.w : s.h), 0) + GAP * (group.length - 1)
    let cursorCross = -totalCross / 2

    group.forEach((n, idx) => {
      const s = sizes[idx]!
      const x = dir === 'TB' ? cursorCross : cursorMain
      const y = dir === 'TB' ? cursorMain : cursorCross
      boxMap.set(n.id, { x, y, w: s.w, h: s.h })
      cursorCross += (dir === 'TB' ? s.w : s.h) + GAP
    })
    cursorMain += maxMain + GAP
  }

  const allBoxes = [...boxMap.values()]
  const diagBounds = union(allBoxes) ?? { x: 0, y: 0, w: 0, h: 0 }
  const anchor = op.origin ?? { x: viewport.x + viewport.w / 2, y: viewport.y + viewport.h / 2 }
  const offsetX = anchor.x - (diagBounds.x + diagBounds.w / 2)
  const offsetY = anchor.y - (diagBounds.y + diagBounds.h / 2)

  let z = startIndex
  const realId = new Map<string, string>()
  const created: Shape[] = []

  for (const n of nodes) {
    const id = crypto.randomUUID()
    realId.set(n.id, id)
    const b = boxMap.get(n.id)!
    const t = n.type === 'ellipse' || n.type === 'math' || n.type === 'note' ? n.type : 'rect'
    created.push({
      id,
      type: t,
      x: Math.round(b.x + offsetX),
      y: Math.round(b.y + offsetY),
      w: b.w,
      h: b.h,
      rotation: 0,
      index: z++,
      color: pickColor(n.color),
      size: 2,
      fill: n.fill ?? t === 'rect',
      ...(t === 'math' ? { latex: n.label } : { text: n.label }),
    })
  }

  for (const e of edges) {
    const fromId = realId.get(e.from)
    const toId = realId.get(e.to)
    const fb = boxMap.get(e.from)
    const tb = boxMap.get(e.to)
    if (!fromId || !toId || !fb || !tb) continue

    const snx = dir === 'TB' ? 0.5 : 1
    const sny = dir === 'TB' ? 1 : 0.5
    const enx = dir === 'TB' ? 0.5 : 0
    const eny = dir === 'TB' ? 0 : 0.5
    const sx = Math.round(fb.x + offsetX + fb.w * snx)
    const sy = Math.round(fb.y + offsetY + fb.h * sny)
    const ex = Math.round(tb.x + offsetX + tb.w * enx)
    const ey = Math.round(tb.y + offsetY + tb.h * eny)

    created.push({
      id: crypto.randomUUID(),
      type: 'arrow',
      x: Math.min(sx, ex),
      y: Math.min(sy, ey),
      rotation: 0,
      index: z++,
      color: pickColor(e.color),
      size: 2,
      start: { x: sx, y: sy, shapeId: fromId, nx: snx, ny: sny },
      end: { x: ex, y: ey, shapeId: toId, nx: enx, ny: eny },
    })

    if (e.label?.trim()) {
      created.push({
        id: crypto.randomUUID(),
        type: 'text',
        x: Math.round((sx + ex) / 2 - 40),
        y: Math.round((sy + ey) / 2 - 14),
        w: 80,
        h: 24,
        rotation: 0,
        index: z++,
        color: '#78716c',
        size: 1,
        text: e.label.trim(),
      })
    }
  }

  return created
}

/** Applies AI operations to the canvas Yjs store as undoable LOCAL transactions. */
export function applyCanvasOps(
  store: Store,
  ops: CanvasOp[],
  viewport: Box,
): { applied: number; bounds: Box | null } {
  const idMap = new Map<string, string>()
  const toCreate: Shape[] = []
  const toUpdate: Record<string, Partial<Shape>> = {}
  const toRemove: string[] = []
  let z = store.topIndex()

  const resolveEnd = (e?: End): End | undefined => {
    if (!e) return undefined
    const mapped = e.shapeId ? (idMap.get(e.shapeId) ?? e.shapeId) : undefined
    return mapped ? { ...e, shapeId: mapped } : { x: e.x, y: e.y }
  }

  for (const op of ops) {
    if (op.op === 'create' && op.shape && VALID_TYPES.has(op.shape.type)) {
      const s = op.shape
      const id = crypto.randomUUID()
      if (s.id) idMap.set(s.id, id)
      toCreate.push({
        id,
        type: s.type,
        x: Number(s.x ?? viewport.x + viewport.w / 2 - 80),
        y: Number(s.y ?? viewport.y + viewport.h / 2 - 40),
        w: s.w !== undefined ? Number(s.w) : (s.type === 'line' || s.type === 'arrow' ? undefined : 160),
        h: s.h !== undefined ? Number(s.h) : (s.type === 'line' || s.type === 'arrow' ? undefined : 70),
        rotation: Number(s.rotation ?? 0),
        index: z++,
        color: pickColor(s.color),
        size: Number(s.size ?? 2),
        fill: Boolean(s.fill),
        text: s.text,
        latex: s.latex,
        name: s.name,
        points: s.points,
        start: resolveEnd(s.start),
        end: resolveEnd(s.end),
      })
    } else if (op.op === 'diagram') {
      const shapes = layoutDiagram(op, viewport, z)
      z += shapes.length
      toCreate.push(...shapes)
    } else if (op.op === 'sketch' && op.path) {
      const sampled = sampleSvgPath(op.path)
      if (sampled.points.length >= 6) {
        toCreate.push({
          id: crypto.randomUUID(),
          type: 'draw',
          x: Number(op.x ?? 0) + sampled.dx,
          y: Number(op.y ?? 0) + sampled.dy,
          rotation: 0,
          index: z++,
          color: pickColor(op.color),
          size: Number(op.size ?? 4),
          points: sampled.points,
          pen: false,
        })
      }
    } else if (op.op === 'update' && op.id && op.patch) {
      const targetId = idMap.get(op.id) ?? op.id
      if (store.shapes.value.has(targetId)) {
        toUpdate[targetId] = { ...op.patch }
      }
    } else if (op.op === 'remove' && Array.isArray(op.ids)) {
      for (const id of op.ids) {
        if (store.shapes.value.has(id)) toRemove.push(id)
      }
    }
  }

  if (toCreate.length) store.create(toCreate)
  if (Object.keys(toUpdate).length) store.update(toUpdate)
  if (toRemove.length) store.remove(toRemove)

  const touchedIds = new Set<string>([
    ...toCreate.map((s) => s.id),
    ...Object.keys(toUpdate),
  ])
  const all = store.shapes.value
  const boxes = [...touchedIds]
    .map((id) => all.get(id))
    .filter((s): s is Shape => !!s)
    .map((s) => pageBounds(s, all))

  return {
    applied: toCreate.length + Object.keys(toUpdate).length + toRemove.length,
    bounds: union(boxes),
  }
}
