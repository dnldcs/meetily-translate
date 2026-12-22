-- Published documents and incomplete batches have separate lifetimes.
CREATE TABLE translation_documents (
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('transcript','summary')),
    source_hash TEXT NOT NULL,
    model TEXT NOT NULL,
    prompt_version INTEGER NOT NULL,
    language_pair TEXT NOT NULL DEFAULT 'es-en',
    published_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    rows_json TEXT NOT NULL,
    PRIMARY KEY (meeting_id, kind)
);
CREATE TABLE translation_checkpoints (
    meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('transcript','summary')),
    source_hash TEXT NOT NULL,
    model TEXT NOT NULL,
    prompt_version INTEGER NOT NULL,
    pieces_json TEXT NOT NULL,
    PRIMARY KEY (meeting_id, kind)
);
