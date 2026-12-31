-- Per-user series follows ("追剧") in the cinema: each account tracks seasons it wants to
-- keep up with. The background sync keeps a matching admin-level subscription alive while
-- the followed season still has missing episodes, so new episodes get acquired automatically.
CREATE TABLE user_follows (
    id                  UUID PRIMARY KEY DEFAULT uuidv7(),
    user_id             UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    media_source        TEXT NOT NULL,
    media_external_id   TEXT NOT NULL,
    media_kind          TEXT NOT NULL CHECK (media_kind IN ('tv', 'anime')),
    target_season       INT NOT NULL,
    title               TEXT NOT NULL DEFAULT '',
    poster_path         TEXT,
    missing_count       INT NOT NULL DEFAULT 0,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (user_id, media_source, media_external_id, target_season)
);

CREATE INDEX idx_user_follows_user_id ON user_follows (user_id);
CREATE INDEX idx_user_follows_media ON user_follows (media_source, media_external_id, target_season);

-- Highest output resolution a user may watch. `NULL` means no limit; the value is the video
-- height (480 / 720 / 1080 / 2160). Sources above the cap are refused for direct play and the
-- transcoder clamps its output to the cap.
ALTER TABLE users ADD COLUMN max_resolution INT;
