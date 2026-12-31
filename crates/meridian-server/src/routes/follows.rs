//! Per-user cinema follows ("追剧"): each account tracks the seasons it wants to keep up
//! with, and a background sync keeps a matching subscription alive while the followed season
//! still misses episodes, so new ones are acquired automatically. Reminders surface the
//! follows whose season still has missing episodes.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use serde::Deserialize;
use tokio::sync::watch;
use uuid::Uuid;

use meridian_db::{DiscoverRepo, FollowsRepo, MediaRepo, UserFollowRecord};

use crate::acquisition::acquire_soon;
use crate::auth_middleware::AuthUser;
use crate::error::ApiError;
use crate::response::{ApiSuccess, RequestId};
use crate::routes::discover::{
    CreateSubscriptionRequest, compute_subscription_progress, subscribe_title,
};
use crate::state::AppState;

/// Body of `PUT /api/v1/cinema/items/{id}/follows`.
#[derive(Debug, Default, Deserialize)]
pub struct FollowSeasonRequest {
    /// The season to follow; omitted picks the latest aired season on `TMDb`.
    pub season: Option<i32>,
}

/// One followed season as the cinema renders it.
#[derive(Debug, serde::Serialize)]
pub struct FollowView {
    #[serde(flatten)]
    pub record: UserFollowRecord,
    pub poster_url: Option<String>,
}

/// `GET /api/v1/cinema/follows` lists the caller's own followed seasons.
pub async fn list_follows(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthUser,
) -> Result<ApiSuccess<Vec<FollowView>>, ApiError> {
    let follows = FollowsRepo::list_by_user(state.db.pool(), auth.user_id)
        .await
        .map_err(|err| ApiError::from_db(&err, &request_id))?;
    let posters = poster_urls(
        &state,
        follows.iter().filter_map(|f| f.poster_path.as_deref()),
    )
    .await
    .map_err(|err| ApiError::from_db(&err, &request_id))?;
    let views = follows
        .into_iter()
        .map(|record| {
            let poster_url = record
                .poster_path
                .as_deref()
                .zip(posters.as_ref())
                .and_then(|(path, map)| map.get(path).cloned());
            FollowView { record, poster_url }
        })
        .collect();
    Ok(ApiSuccess::ok(views, request_id))
}

/// `PUT /api/v1/cinema/items/{id}/follows` follows one season of a library series.
pub async fn follow_item(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthUser,
    AxumPath(media_item_id): AxumPath<Uuid>,
    Json(payload): Json<FollowSeasonRequest>,
) -> Result<ApiSuccess<FollowView>, ApiError> {
    let pool = state.db.pool();
    let item = MediaRepo::find_item_row_by_id(pool, media_item_id)
        .await
        .map_err(|err| ApiError::from_db(&err, &request_id))?
        .ok_or_else(|| ApiError::not_found("未找到指定的影视条目", &request_id))?;

    crate::routes::playback::verify_library_access(
        &auth.allowed_library_ids,
        item.library_id,
        &request_id,
    )?;

    if item.media_source != "tmdb" {
        return Err(ApiError::bad_request(
            "FOLLOW_UNSUPPORTED_SOURCE",
            "该条目不是 TMDb 来源，暂不支持追剧",
            &request_id,
        ));
    }
    if !matches!(item.media_kind.as_str(), "tv" | "anime") {
        return Err(ApiError::bad_request(
            "FOLLOW_UNSUPPORTED_KIND",
            "只支持追剧集，电影可以用收藏或求片",
            &request_id,
        ));
    }
    let tmdb_id = item
        .media_external_id
        .parse::<u64>()
        .map_err(|_| ApiError::bad_request("FOLLOW_BAD_ID", "条目的 TMDb 编号无效", &request_id))?;
    let season = payload.season.map(|s| s.max(0));

    // The follow rides on the ordinary subscription machinery: creating it starts the
    // automatic acquisition of whatever episodes the season is still missing.
    let subscription_payload = CreateSubscriptionRequest {
        tmdb_id,
        media_kind: item.media_kind.clone(),
        title: item.title.clone(),
        original_title: item.original_title.clone(),
        release_year: item.release_year,
        poster_path: item.poster_path.clone(),
        overview: item.overview.clone(),
        target_season: season,
    };
    let (subscription, _) =
        subscribe_title(&state, auth.user_id, subscription_payload, &request_id).await?;

    let followed_season = subscription.target_season.unwrap_or(season.unwrap_or(1));
    let mut record = FollowsRepo::follow(
        pool,
        auth.user_id,
        &item.media_source,
        &item.media_external_id,
        &item.media_kind,
        followed_season,
        &item.title,
        item.poster_path.as_deref(),
    )
    .await
    .map_err(|err| ApiError::from_db(&err, &request_id))?;
    let missing = i32::try_from(subscription.missing_episodes.len()).unwrap_or(i32::MAX);
    FollowsRepo::set_missing_count(pool, record.id, missing)
        .await
        .map_err(|err| ApiError::from_db(&err, &request_id))?;
    record.subscription_state = Some(subscription.state);

    let poster_url = match record.poster_path.as_deref() {
        Some(path) => poster_urls(&state, std::iter::once(path))
            .await
            .map_err(|err| ApiError::from_db(&err, &request_id))?
            .and_then(|map| map.get(path).cloned()),
        None => None,
    };
    Ok(ApiSuccess::ok(
        FollowView { record, poster_url },
        request_id,
    ))
}

/// `DELETE /api/v1/cinema/follows/{id}` stops following one season. When nobody else follows
/// it and the caller owned the driving subscription, that subscription is removed too.
pub async fn unfollow_item(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthUser,
    AxumPath(follow_id): AxumPath<Uuid>,
) -> Result<ApiSuccess<serde_json::Value>, ApiError> {
    let pool = state.db.pool();
    let follow = FollowsRepo::find_owned(pool, follow_id, auth.user_id)
        .await
        .map_err(|err| ApiError::from_db(&err, &request_id))?
        .ok_or_else(|| ApiError::not_found("未找到这条追剧记录", &request_id))?;

    FollowsRepo::unfollow(pool, follow_id, auth.user_id)
        .await
        .map_err(|err| ApiError::from_db(&err, &request_id))?;

    let others = FollowsRepo::count_others_by_media(
        pool,
        &follow.media_source,
        &follow.media_external_id,
        follow.target_season,
        auth.user_id,
    )
    .await
    .map_err(|err| ApiError::from_db(&err, &request_id))?;
    if others == 0
        && let Some(subscription) = DiscoverRepo::find_subscription_by_media(
            pool,
            &follow.media_source,
            &follow.media_external_id,
            Some(follow.target_season),
        )
        .await
        .map_err(|err| ApiError::from_db(&err, &request_id))?
        && subscription.user_id == auth.user_id
        && !matches!(
            subscription.state.as_str(),
            "fulfilled" | "washing" | "completed"
        )
        && DiscoverRepo::delete_subscription(pool, subscription.id)
            .await
            .map_err(|err| ApiError::from_db(&err, &request_id))?
            .is_some()
    {
        state.event_bus.publish_admin(
            "subscription.updated",
            serde_json::json!({ "action": "deleted", "subscription_id": subscription.id }),
        );
    }

    Ok(ApiSuccess::ok(
        serde_json::json!({ "deleted": true }),
        request_id,
    ))
}

/// Rechecks every follow against `TMDb` and the library, refreshes the missing-episode
/// counters, and (re)creates subscriptions for seasons that gained missing episodes.
pub(crate) async fn sync_all_follows(state: &AppState) -> Result<usize, meridian_db::DbError> {
    let pool = state.db.pool();
    let follows = FollowsRepo::list_all(pool).await?;
    let mut touched = 0usize;
    for follow in follows {
        let Ok(tmdb_id) = follow.media_external_id.parse::<u64>() else {
            continue;
        };
        let Some((next_state, missing)) = compute_subscription_progress(
            state,
            tmdb_id,
            &follow.media_kind,
            Some(follow.target_season),
        )
        .await
        else {
            continue;
        };
        let missing_count = i32::try_from(missing.len()).unwrap_or(i32::MAX);
        FollowsRepo::set_missing_count(pool, follow.id, missing_count).await?;

        if next_state != "searching" {
            continue;
        }
        touched += 1;
        let payload = CreateSubscriptionRequest {
            tmdb_id,
            media_kind: follow.media_kind.clone(),
            title: follow.title.clone(),
            original_title: None,
            release_year: None,
            poster_path: follow.poster_path.clone(),
            overview: None,
            target_season: Some(follow.target_season),
        };
        let request_id = format!("follow_sync_{}", follow.id.simple());
        if let Ok((subscription, _created)) =
            subscribe_title(state, follow.user_id, payload, &request_id).await
            && subscription.state == "fulfilled"
        {
            // Stale fulfilled record: new episodes aired since, so push it back to searching.
            if DiscoverRepo::update_subscription_state(
                pool,
                subscription.id,
                "searching",
                Some(&missing),
            )
            .await?
            .is_some()
            {
                acquire_soon(state, subscription.id);
            }
        }
    }
    Ok(touched)
}

/// Runs [`sync_all_follows`] periodically.
pub fn spawn_follows_sync(state: AppState, mut shutdown_rx: watch::Receiver<bool>) {
    tokio::spawn(async move {
        const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
        const START_DELAY: Duration = Duration::from_secs(120);
        let mut ticker = tokio::time::interval(INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        tokio::time::sleep(START_DELAY).await;
        loop {
            tokio::select! {
                res = shutdown_rx.changed() => {
                    if res.is_err() || *shutdown_rx.borrow() {
                        break;
                    }
                }
                _ = ticker.tick() => {
                    match sync_all_follows(&state).await {
                        Ok(n) if n > 0 => {
                            tracing::info!(follows = n, "follow sync reacquired seasons");
                        }
                        Ok(_) => {}
                        Err(err) => tracing::warn!(error = %err, "follow sync failed"),
                    }
                }
            }
        }
    });
}

/// Resolves `TMDb` poster paths to URLs; `None` when the `TMDb` client is unavailable.
async fn poster_urls(
    state: &AppState,
    paths: impl Iterator<Item = &str>,
) -> Result<Option<std::collections::HashMap<String, String>>, meridian_db::DbError> {
    let paths: Vec<&str> = paths.collect();
    if paths.is_empty() {
        return Ok(None);
    }
    let Some(client) = state.media_pipeline.build_tmdb_client().await.ok() else {
        return Ok(None);
    };
    Ok(Some(
        paths
            .into_iter()
            .map(|path| (path.to_owned(), client.image_url(path, "w342")))
            .collect(),
    ))
}
