CREATE TABLE downloads (
    id              TEXT PRIMARY KEY,
    url             TEXT NOT NULL,
    kind            TEXT NOT NULL DEFAULT 'http',      -- http | media
    state           TEXT NOT NULL,
    dest_dir        TEXT NOT NULL,
    final_path      TEXT,
    filename        TEXT,
    total_bytes     INTEGER,
    downloaded_bytes INTEGER NOT NULL DEFAULT 0,
    format_selector TEXT,
    priority        INTEGER NOT NULL DEFAULT 0,
    queue_position  INTEGER NOT NULL DEFAULT 0,
    error           TEXT,
    sha256          TEXT,
    avg_bps         REAL,
    created_at_ms   INTEGER NOT NULL,
    updated_at_ms   INTEGER NOT NULL,
    completed_at_ms INTEGER
);
CREATE INDEX downloads_state ON downloads(state);
CREATE INDEX downloads_queue ON downloads(priority DESC, queue_position ASC);

-- Checkpoint (completed ranges + validators); authoritative copy also lives
-- next to the partial file and is reconciled with it on resume.
CREATE TABLE segments (
    download_id     TEXT PRIMARY KEY REFERENCES downloads(id) ON DELETE CASCADE,
    checkpoint_json TEXT NOT NULL,
    updated_at_ms   INTEGER NOT NULL
);

CREATE TABLE media_metadata (
    download_id     TEXT PRIMARY KEY REFERENCES downloads(id) ON DELETE CASCADE,
    title           TEXT,
    uploader        TEXT,
    duration_secs   REAL,
    thumbnail_url   TEXT,
    extractor       TEXT,
    info_json       TEXT NOT NULL
);

CREATE TABLE formats (
    download_id     TEXT NOT NULL REFERENCES downloads(id) ON DELETE CASCADE,
    format_id       TEXT NOT NULL,
    ext             TEXT,
    height          INTEGER,
    vcodec          TEXT,
    acodec          TEXT,
    tbr             REAL,
    filesize        INTEGER,
    PRIMARY KEY (download_id, format_id)
);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE history (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    download_id    TEXT,
    url            TEXT NOT NULL,
    final_path     TEXT,
    state          TEXT NOT NULL,
    bytes          INTEGER,
    avg_bps        REAL,
    error          TEXT,
    finished_at_ms INTEGER NOT NULL
);
CREATE INDEX history_time ON history(finished_at_ms DESC);

CREATE TABLE benchmark_runs (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    scenario      TEXT NOT NULL,
    tool          TEXT NOT NULL,
    result_json   TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL
);

-- Learned per-host behaviour. No credentials, no paths, no full URLs.
CREATE TABLE host_profiles (
    host               TEXT PRIMARY KEY,
    best_connections   INTEGER NOT NULL,
    max_ok_connections INTEGER,
    rate_limited_count INTEGER NOT NULL DEFAULT 0,
    last_avg_bps       REAL,
    samples            INTEGER NOT NULL DEFAULT 0,
    updated_at_ms      INTEGER NOT NULL
);
