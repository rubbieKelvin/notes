-- Documentation Spaces: GitBook-style multi-page documentation with draft/publish versions,
-- hierarchical sections/pages, public & private sharing, and PostgreSQL full-text search.

CREATE TABLE spaces (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    title TEXT NOT NULL DEFAULT 'Untitled Docs',
    slug TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    icon TEXT NOT NULL DEFAULT '',
    accent_color TEXT NOT NULL DEFAULT '',
    is_public BOOLEAN NOT NULL DEFAULT FALSE,
    default_version_id UUID,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (user_id, slug)
);
CREATE INDEX spaces_user_recent ON spaces (user_id, updated_at DESC);

-- Space-owned pages are backed by documents, excluded from "All notes" via space_id IS NOT NULL.
ALTER TABLE documents ADD COLUMN space_id UUID REFERENCES spaces(id) ON DELETE CASCADE;
CREATE INDEX documents_space ON documents (space_id) WHERE space_id IS NOT NULL;

CREATE TABLE space_shares (
    space_id UUID NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
    email TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('view', 'edit')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (space_id, email)
);
CREATE INDEX space_shares_email ON space_shares (email);

-- Draft tree of sections and pages inside a space.
CREATE TABLE space_pages (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    space_id UUID NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
    parent_id UUID REFERENCES space_pages(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('section', 'page')),
    title TEXT NOT NULL,
    slug TEXT NOT NULL,
    doc_id UUID REFERENCES documents(id) ON DELETE CASCADE,
    position INT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (space_id, slug)
);
CREATE INDEX space_pages_tree ON space_pages (space_id, parent_id, position);

-- Published version snapshots of a space.
CREATE TABLE space_versions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    space_id UUID NOT NULL REFERENCES spaces(id) ON DELETE CASCADE,
    label TEXT NOT NULL,
    published_by UUID REFERENCES users(id) ON DELETE SET NULL,
    published_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (space_id, label)
);
CREATE INDEX space_versions_space ON space_versions (space_id, published_at DESC);

-- Frozen snapshot of each section/page in a published version, with generated tsvector for search.
CREATE TABLE space_published_pages (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    version_id UUID NOT NULL REFERENCES space_versions(id) ON DELETE CASCADE,
    page_id UUID NOT NULL,
    parent_page_id UUID,
    kind TEXT NOT NULL CHECK (kind IN ('section', 'page')),
    title TEXT NOT NULL,
    slug TEXT NOT NULL,
    position INT NOT NULL DEFAULT 0,
    yjs_state BYTEA,
    plain_text TEXT NOT NULL DEFAULT '',
    search_vec TSVECTOR GENERATED ALWAYS AS (
        to_tsvector('english', coalesce(title, '') || ' ' || coalesce(plain_text, ''))
    ) STORED,
    UNIQUE (version_id, page_id),
    UNIQUE (version_id, slug)
);
CREATE INDEX space_published_pages_tree ON space_published_pages (version_id, parent_page_id, position);
CREATE INDEX space_published_pages_search ON space_published_pages USING GIN (search_vec);
