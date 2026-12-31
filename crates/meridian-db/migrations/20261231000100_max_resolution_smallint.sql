-- `max_resolution` was created as INT (INT4) but the Rust side decodes it as
-- `Option<i16>` (INT2). Align the column type with the code; values are video
-- heights (480 / 720 / 1080 / 2160), well within SMALLINT range.
ALTER TABLE users ALTER COLUMN max_resolution TYPE SMALLINT;
