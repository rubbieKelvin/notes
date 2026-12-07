-- Daily check-ins (mood, question, answer, optional image, publish status) and carried-over task items.
CREATE TABLE checkins (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    checkin_id UUID NOT NULL,
    doc_id UUID NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    day DATE NOT NULL,
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'published')),
    mood_color TEXT CHECK (mood_color IN ('green', 'yellow', 'red')),
    mood_emoji TEXT,
    question TEXT NOT NULL DEFAULT '',
    answer TEXT NOT NULL DEFAULT '',
    image_file_id UUID REFERENCES files(id) ON DELETE SET NULL,
    published_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (checkin_id, day)
);
CREATE INDEX checkins_lookup ON checkins (checkin_id, day DESC);

CREATE TABLE checkin_items (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    checkin_id UUID NOT NULL,
    doc_id UUID NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('plan', 'happened')),
    text TEXT NOT NULL,
    done BOOLEAN NOT NULL DEFAULT FALSE,
    planned_day DATE NOT NULL,
    completed_day DATE,
    position INT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX checkin_items_lookup ON checkin_items (checkin_id, planned_day, completed_day);
