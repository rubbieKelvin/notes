import { describe, expect, it } from 'vitest'
import { layoutDiagram, sampleSvgPath } from './canvasAi'

describe('canvasAi', () => {
  it('samples SVG paths into normalized [x, y, pressure] draw strokes', () => {
    const res = sampleSvgPath('M 10 20 L 40 20 Q 60 20 60 40')
    expect(res.dx).toBe(10)
    expect(res.dy).toBe(20)
    expect(res.points.length).toBeGreaterThanOrEqual(9)
    expect(res.points.length % 3).toBe(0)
    expect(res.points[0]).toBe(0)
    expect(res.points[1]).toBe(0)
  })

  it('lays out diagram nodes and bound arrows without overlapping', () => {
    const shapes = layoutDiagram(
      {
        op: 'diagram',
        direction: 'TB',
        nodes: [
          { id: 'a', label: 'Client' },
          { id: 'b', label: 'API Server' },
          { id: 'c', label: 'Database' },
        ],
        edges: [
          { from: 'a', to: 'b', label: 'REST' },
          { from: 'b', to: 'c' },
        ],
      },
      { x: 0, y: 0, w: 800, h: 600 },
      1,
    )
    const rects = shapes.filter((s) => s.type === 'rect')
    const arrows = shapes.filter((s) => s.type === 'arrow')
    expect(rects).toHaveLength(3)
    expect(arrows).toHaveLength(2)
    expect(rects[0]!.y).toBeLessThan(rects[1]!.y)
    expect(rects[1]!.y).toBeLessThan(rects[2]!.y)
    expect(arrows[0]!.start?.shapeId).toBe(rects[0]!.id)
    expect(arrows[0]!.end?.shapeId).toBe(rects[1]!.id)
  })
})
