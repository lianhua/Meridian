//! Typed `PostgreSQL` repository for per-user cinema follows ("追剧").

use serde::Serialize;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::DbError;

/// One followed season of one user. Metadata mirrors the followed library item, so the cinema
/// can render the list without extra lookups; `missing_count` is refreshed by the follow sync.
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct UserFollowRecord {
    pub id: Uuid,
    pub user_id: Uuid,
    pub media_source: String,
    pub media_external_id: String,
    pub media_kind: String,
    pub target_season: i32,
    pub title: String,
    pub poster_path: Option<String>,
    pub missing_count: i32,
    /// State of the newest non-rejected subscription for the same season, if any.
    #[sqlx(default)]
    pub subscription_state: Option<String>,
    /// One library item of the followed title, so the cinema can link to its detail page.
    #[sqlx(default)]
    pub media_item_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

pub struct FollowsRepo;

impl FollowsRepo {
    /// Follows one season for a user; returns the row either way.
    #[allow(clippy::too_many_arguments)]
    pub async fn follow(
        pool: &PgPool,
        user_id: Uuid,
        media_source: &str,
        media_external_id: &str,
        media_kind: &str,
        target_season: i32,
        title: &str,
        poster_path: Option<&str>,
    ) -> Result<UserFollowRecord, DbError> {
        sqlx::query_as::<_, UserFollowRecord>(
            "INSERT INTO user_follows ( \
                 user_id, media_source, media_external_id, media_kind, \
                 target_season, title, poster_path \
             ) VALUES ($1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (user_id, media_source, media_external_id, target_season) DO UPDATE \
                 SET title = EXCLUDED.title, \
                     poster_path = EXCLUDED.poster_path, \
                     updated_at = now() \
             RETURNING id, user_id, media_source, media_external_id, media_kind, \
                 target_season, title, poster_path, missing_count, created_at, updated_at",
        )
        .bind(user_id)
        .bind(media_source)
        .bind(media_external_id)
        .bind(media_kind)
        .bind(target_season)
        .bind(title)
        .bind(poster_path)
        .fetch_one(pool)
        .await
        .map_err(Into::into)
    }

    /// Removes one of the user's follows; `true` when a row was theirs and is now gone.
    pub async fn unfollow(pool: &PgPool, id: Uuid, user_id: Uuid) -> Result<bool, DbError> {
        let res = sqlx::query("DELETE FROM user_follows WHERE id = $1 AND user_id = $2")
            .bind(id)
            .bind(user_id)
            .execute(pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    /// All seasons one user follows, newest first, with the linked subscription state.
    pub async fn list_by_user(
        pool: &PgPool,
        user_id: Uuid,
    ) -> Result<Vec<UserFollowRecord>, DbError> {
        sqlx::query_as::<_, UserFollowRecord>(
            "SELECT f.id, f.user_id, f.media_source, f.media_external_id, f.media_kind, \
                 f.target_season, f.title, f.poster_path, f.missing_count, \
                 s.state AS subscription_state, mi.media_item_id, f.created_at, f.updated_at \
             FROM user_follows f \
             LEFT JOIN LATERAL ( \
                 SELECT state FROM subscriptions s2 \
                 WHERE s2.media_source = f.media_source \
                   AND s2.media_external_id = f.media_external_id \
                   AND s2.target_season = f.target_season \
                   AND s2.state <> 'rejected' \
                 ORDER BY s2.updated_at DESC LIMIT 1 \
             ) s ON TRUE \
             LEFT JOIN LATERAL ( \
                 SELECT m.id AS media_item_id FROM media_items m \
                 WHERE m.media_source = f.media_source \
                   AND m.media_external_id = f.media_external_id \
                 LIMIT 1 \
             ) mi ON TRUE \
             WHERE f.user_id = $1 ORDER BY f.updated_at DESC",
        )
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(Into::into)
    }

    /// Every follow, for the background sync.
    pub async fn list_all(pool: &PgPool) -> Result<Vec<UserFollowRecord>, DbError> {
        sqlx::query_as::<_, UserFollowRecord>(
            "SELECT id, user_id, media_source, media_external_id, media_kind, \
                 target_season, title, poster_path, missing_count, created_at, updated_at \
             FROM user_follows ORDER BY updated_at DESC LIMIT 500",
        )
        .fetch_all(pool)
        .await
        .map_err(Into::into)
    }

    /// Stores how many aired episodes the season is still missing, for reminders.
    pub async fn set_missing_count(pool: &PgPool, id: Uuid, count: i32) -> Result<(), DbError> {
        sqlx::query("UPDATE user_follows SET missing_count = $2, updated_at = now() WHERE id = $1")
            .bind(id)
            .bind(count)
            .execute(pool)
            .await?;
        Ok(())
    }

    /// Looks up one follow owned by `user_id`.
    pub async fn find_owned(
        pool: &PgPool,
        id: Uuid,
        user_id: Uuid,
    ) -> Result<Option<UserFollowRecord>, DbError> {
        sqlx::query_as::<_, UserFollowRecord>(
            "SELECT id, user_id, media_source, media_external_id, media_kind, \
                 target_season, title, poster_path, missing_count, created_at, updated_at \
             FROM user_follows WHERE id = $1 AND user_id = $2",
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(Into::into)
    }

    /// How many users still follow the same season, excluding `except_user`.
    pub async fn count_others_by_media(
        pool: &PgPool,
        media_source: &str,
        media_external_id: &str,
        target_season: i32,
        except_user: Uuid,
    ) -> Result<i64, DbError> {
        sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM user_follows \
             WHERE media_source = $1 AND media_external_id = $2 \
               AND target_season = $3 AND user_id <> $4",
        )
        .bind(media_source)
        .bind(media_external_id)
        .bind(target_season)
        .bind(except_user)
        .fetch_one(pool)
        .await
        .map_err(Into::into)
    }
}
