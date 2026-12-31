import { useState } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Button } from './Button'
import { Dialog } from './Dialog'
import { GlassSelect } from './GlassSelect'
import { CheckIcon, RefreshIcon } from './Icons'
import {
  checkUpgrades,
  formatBytes,
  takeUpgrade,
  type LibraryPreviewItem,
  type UpgradeOffer,
} from '../lib/api'
import { episodeRanges, errorText } from '../lib/format'

export interface UpgradeTarget {
  item: LibraryPreviewItem
  /** `null` for a film, or the latest season of a series. */
  season: number | null
  /** Only list resources that cover these missing episodes. */
  missingEpisodes?: number[]
}

const offerKey = (o: UpgradeOffer) => `${o.instance_id}:${o.candidate.id}`

/** New episodes and better versions the resource channels have for a title. */
export function UpgradeDialog({ target, onClose }: { target: UpgradeTarget | null; onClose: () => void }) {
  return (
    <Dialog open={target !== null} onClose={onClose} title={target?.item.title} width="lg">
      {target ? <Offers key={`${target.item.id}:${target.season}`} target={target} /> : null}
    </Dialog>
  )
}

function Offers({ target }: { target: UpgradeTarget }) {
  const queryClient = useQueryClient()
  const [season, setSeason] = useState(target.season)
  const [taken, setTaken] = useState<Set<string>>(() => new Set())
  const check = useQuery({
    queryKey: ['upgrades', target.item.id, season],
    queryFn: () => checkUpgrades(target.item.id, season),
    // Every check asks the channels, so only an explicit one repeats it.
    staleTime: Infinity,
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
  })
  const data = check.data
  const take = useMutation({
    mutationFn: (offer: UpgradeOffer) => takeUpgrade(target.item.id, data?.season ?? null, offer),
    onSuccess: (_, offer) => {
      setTaken((prev) => new Set(prev).add(offerKey(offer)))
      void queryClient.invalidateQueries({ queryKey: ['discover', 'acquisitions'] })
    },
  })
  const error = check.error ?? take.error
  const checked = data?.season ?? season
  const missing = target.missingEpisodes?.length ? target.missingEpisodes : null
  const allOffers = data?.offers ?? []
  const offers = missing
    ? allOffers.filter((o) => o.new_episodes.some((e) => missing.includes(e)))
    : allOffers

  return (
    <>
      <div className="flex items-center gap-2 pb-3">
        {!missing && data && data.seasons.length > 1 && checked !== null ? (
          <div className="w-28">
            <GlassSelect
              size="sm"
              ariaLabel="季"
              value={String(checked)}
              onChange={(v) => setSeason(Number(v))}
              options={data.seasons.map((s) => ({ value: String(s), label: `第 ${s} 季` }))}
            />
          </div>
        ) : null}
        <span className="min-w-0 flex-1 text-xs" style={{ color: 'var(--mrd-text-secondary)' }}>
          {data && !check.isFetching
            ? summary(offers.length, allOffers.length, data.found, data.note, missing !== null)
            : null}
        </span>
        <Button size="sm" disabled={check.isFetching} onClick={() => void check.refetch()}>
          <RefreshIcon size={13} />
          重新检查
        </Button>
      </div>
      {error ? (
        <p className="pb-2 text-xs" style={{ color: 'var(--mrd-danger)' }}>
          {errorText(error)}
        </p>
      ) : null}
      {check.isFetching ? (
        <div className="flex justify-center py-12">
          <span className="h-5 w-5 animate-spin rounded-full border-2 border-current border-t-transparent opacity-40" />
        </div>
      ) : (
        <ul className="space-y-2">
          {offers.map((offer) => (
            <OfferRow
              key={offerKey(offer)}
              offer={offer}
              taken={taken.has(offerKey(offer))}
              pending={take.isPending && offerKey(take.variables) === offerKey(offer)}
              disabled={take.isPending}
              onTake={() => take.mutate(offer)}
            />
          ))}
        </ul>
      )}
    </>
  )
}

function summary(offers: number, allOffers: number, found: number, note: string | null, missingOnly: boolean): string {
  if (offers > 0) return `${offers} 个${missingOnly ? '可补缺集' : '可用'}${note ? ` · ${note}` : ''}`
  if (missingOnly && allOffers > 0) return `找到 ${allOffers} 个资源，都不能补齐缺失集`
  if (note) return note
  return found > 0 ? `找到 ${found} 个资源，都不比库里的好` : '没有找到资源'
}

function OfferRow({
  offer,
  taken,
  pending,
  disabled,
  onTake,
}: {
  offer: UpgradeOffer
  taken: boolean
  pending: boolean
  disabled: boolean
  onTake: () => void
}) {
  const { candidate: c } = offer
  return (
    <li
      className="flex items-center gap-3 rounded-2xl border p-3"
      style={{ borderColor: 'var(--mrd-border-subtle)', backgroundColor: 'var(--mrd-bg-subtle)' }}
    >
      <div className="min-w-0 flex-1">
        <p className="line-clamp-2 text-xs font-medium wrap-anywhere">{c.title}</p>
        <div
          className="mt-1.5 flex flex-wrap items-center gap-x-2.5 gap-y-1 text-[11px] tabular-nums"
          style={{ color: 'var(--mrd-text-secondary)' }}
        >
          <span>{offer.channel}</span>
          {c.size_bytes ? <span>{formatBytes(c.size_bytes)}</span> : null}
          <span style={{ color: 'var(--mrd-success)' }}>
            {offer.held_score === null ? `${offer.score} 分` : `${offer.held_score} → ${offer.score} 分`}
          </span>
          {offer.new_episodes.length > 0 ? (
            <span style={{ color: 'var(--mrd-accent)' }}>新增 {episodeRanges(offer.new_episodes)} 集</span>
          ) : null}
          {offer.better_episodes.length > 0 ? <span>替换 {episodeRanges(offer.better_episodes)} 集</span> : null}
        </div>
      </div>
      {taken ? (
        <CheckIcon size={16} className="mx-4 shrink-0" style={{ color: 'var(--mrd-success)' }} />
      ) : (
        <Button size="sm" variant="primary" disabled={disabled} onClick={onTake}>
          {pending ? '获取中…' : offer.cost > 0 ? `${offer.cost} ${offer.unit}获取` : '获取'}
        </Button>
      )}
    </li>
  )
}
