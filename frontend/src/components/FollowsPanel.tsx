import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { Button } from './Button'
import { ThumbHashImage } from './ThumbHashImage'
import { BellIcon, TrashIcon } from './Icons'
import { fetchCinemaFollows, mediaImageUrl, unfollowSeason, type FollowView } from '../lib/api'
import { errorText } from '../lib/format'

const STATE_LABEL: Record<string, string> = {
  requested: '排队中',
  approved: '已批准',
  searching: '找资源中',
  acquiring: '下载中',
  fulfilled: '已集齐',
  washing: '洗版中',
  completed: '已完结',
}

const GRID =
  'grid grid-cols-2 gap-x-3 gap-y-5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6'

/** The caller's own followed seasons, with missing-episode reminders. */
export function FollowsPanel() {
  const queryClient = useQueryClient()
  const followsQuery = useQuery({
    queryKey: ['cinema', 'follows'],
    queryFn: fetchCinemaFollows,
  })

  const unfollow = useMutation({
    mutationFn: (followId: string) => unfollowSeason(followId),
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: ['cinema', 'follows'] }),
  })

  const follows = followsQuery.data ?? []
  const withNew = follows.filter((f) => f.missing_count > 0)

  return (
    <section className="space-y-5">
      <div className="mrd-surface flex flex-wrap items-center justify-between gap-3 rounded-[22px] px-4 py-3.5 sm:px-5">
        <div className="min-w-0">
          <h1 className="text-base font-semibold tracking-tight">我的追剧</h1>
          <p className="mt-0.5 text-xs" style={{ color: 'var(--mrd-text-tertiary)' }}>
            {follows.length > 0
              ? `共 ${follows.length} 部在追${withNew.length > 0 ? `，${withNew.length} 部有新集待补` : ''}`
              : '在剧集详情页点「追剧」，更新的集会自动找资源入库。'}
          </p>
        </div>
        {withNew.length > 0 ? (
          <span
            className="inline-flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-xs font-medium"
            style={{ backgroundColor: 'rgba(245,158,11,.14)', color: 'var(--mrd-warning)' }}
          >
            <BellIcon size={13} />
            {withNew.length} 部有新集
          </span>
        ) : null}
      </div>

      {followsQuery.isLoading ? (
        <div
          className="mrd-surface flex min-h-[40vh] items-center justify-center rounded-[24px] text-sm"
          style={{ color: 'var(--mrd-text-secondary)' }}
        >
          正在载入追剧列表…
        </div>
      ) : follows.length === 0 ? (
        <div
          className="mrd-surface rounded-[24px] p-12 text-center text-sm"
          style={{ color: 'var(--mrd-text-secondary)' }}
        >
          还没有在追的剧集。去「剧集」或「动画」里找一部，点进详情页追起来。
        </div>
      ) : (
        <div className={GRID}>
          {follows.map((follow) => (
            <FollowCard
              key={follow.id}
              follow={follow}
              unfollowPending={unfollow.isPending && unfollow.variables === follow.id}
              onUnfollow={() => unfollow.mutate(follow.id)}
              error={
                unfollow.error && unfollow.variables === follow.id ? errorText(unfollow.error) : null
              }
            />
          ))}
        </div>
      )}
    </section>
  )
}

function FollowCard({
  follow,
  unfollowPending,
  onUnfollow,
  error,
}: {
  follow: FollowView
  unfollowPending: boolean
  onUnfollow: () => void
  error: string | null
}) {
  // The follow's poster_path is a library image reference; the TMDb URL is the fallback.
  const poster = mediaImageUrl(follow.poster_path) ?? follow.poster_url
  const itemId = follow.media_item_id
  const stateLabel = follow.subscription_state
    ? (STATE_LABEL[follow.subscription_state] ?? follow.subscription_state)
    : null

  return (
    <div className="flex flex-col">
      <div className="relative overflow-hidden rounded-[18px]">
        {itemId && poster ? (
          <Link
            to="/cinema/item/$itemId"
            params={{ itemId }}
            className="block"
          >
            <ThumbHashImage
              src={poster}
              alt={follow.title}
              className="aspect-[2/3] w-full bg-black/5 object-cover"
            />
          </Link>
        ) : poster ? (
          <ThumbHashImage
            src={poster}
            alt={follow.title}
            className="aspect-[2/3] w-full bg-black/5 object-cover"
          />
        ) : (
          <div
            className="flex aspect-[2/3] w-full items-center justify-center bg-black/5 text-xs"
            style={{ color: 'var(--mrd-text-tertiary)' }}
          >
            {follow.title}
          </div>
        )}
        {follow.missing_count > 0 ? (
          <span
            className="absolute left-2 top-2 rounded-lg px-2 py-1 text-[11px] font-semibold"
            style={{ backgroundColor: 'rgba(15,23,42,.78)', color: '#fbbf24' }}
          >
            缺 {follow.missing_count} 集
          </span>
        ) : null}
      </div>
      <div className="mt-2 flex items-start justify-between gap-1 px-0.5">
        <div className="min-w-0 flex-1">
          {itemId ? (
            <Link
              to="/cinema/item/$itemId"
              params={{ itemId }}
              className="block truncate text-[13px] font-medium leading-snug transition-opacity hover:opacity-80"
            >
              {follow.title}
            </Link>
          ) : (
            <p className="truncate text-[13px] font-medium leading-snug">{follow.title}</p>
          )}
          <p className="mt-0.5 flex flex-wrap items-center gap-x-1.5 text-[11px]" style={{ color: 'var(--mrd-text-tertiary)' }}>
            <span>第 {follow.target_season} 季</span>
            {stateLabel ? (
              <>
                <span>·</span>
                <span>{stateLabel}</span>
              </>
            ) : null}
          </p>
        </div>
        <Button
          size="sm"
          variant="ghost"
          disabled={unfollowPending}
          onClick={onUnfollow}
          title="取消追这部剧的这一季"
          className="!px-1.5"
        >
          <TrashIcon size={13} />
        </Button>
      </div>
      {error ? (
        <p className="mt-1 px-0.5 text-[11px]" style={{ color: 'var(--mrd-danger)' }}>
          {error}
        </p>
      ) : null}
    </div>
  )
}
