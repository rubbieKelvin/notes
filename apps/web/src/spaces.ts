import type { Role } from './api'

export type SpaceSummary = {
  id: string
  title: string
  slug: string
  description: string
  icon: string
  accent_color: string
  is_public: boolean
  default_version_id: string | null
  published_version_label: string | null
  page_count: number
  role: Role
  owner_name: string
  owner_username: string | null
  updated_at: string
}

export type DraftPage = {
  id: string
  parent_id: string | null
  kind: 'section' | 'page'
  title: string
  slug: string
  doc_id: string | null
  position: number
}

export type SpaceVersion = {
  id: string
  label: string
  published_at: string
}

export type SpaceShare = {
  email: string
  role: 'view' | 'edit'
  name: string | null
}

export type PublishedTreeItem = {
  page_id: string
  parent_page_id: string | null
  kind: 'section' | 'page'
  title: string
  slug: string
  position: number
}

export type SpaceReadResponse = {
  space: {
    id: string
    title: string
    slug: string
    description: string
    icon: string
    accent_color: string
    is_public: boolean
    owner_name: string
    owner_username: string
  }
  version: SpaceVersion
  versions: SpaceVersion[]
  tree: PublishedTreeItem[]
  page: {
    page_id: string
    title: string
    slug: string
    state: string
  } | null
}

export type SearchHit = {
  page_id: string
  title: string
  slug: string
  section_title: string | null
  snippet: string
}

export type TreeNode<T> = {
  item: T
  children: TreeNode<T>[]
}

/** Builds a nested tree from flat items, preserving position order. */
export function buildTree<T>(
  items: T[],
  getId: (t: T) => string,
  getParent: (t: T) => string | null,
): TreeNode<T>[] {
  const byParent = new Map<string | null, T[]>()
  for (const item of items) {
    const p = getParent(item)
    const list = byParent.get(p) ?? []
    list.push(item)
    byParent.set(p, list)
  }
  const visit = (parentId: string | null): TreeNode<T>[] =>
    (byParent.get(parentId) ?? []).map((item) => ({
      item,
      children: visit(getId(item)),
    }))
  return visit(null)
}

/** Flattens a tree in depth-first reading order, keeping only items matching `keep`. */
export function flattenReadingOrder<T>(nodes: TreeNode<T>[], keep: (t: T) => boolean): T[] {
  const out: T[] = []
  const walk = (list: TreeNode<T>[]) => {
    for (const n of list) {
      if (keep(n.item)) out.push(n.item)
      walk(n.children)
    }
  }
  walk(nodes)
  return out
}
