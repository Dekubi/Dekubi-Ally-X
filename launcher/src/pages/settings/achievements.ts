import { invoke } from '@tauri-apps/api/core'
import { t } from '../../i18n'
import { el, tx } from '../../render'
import { state } from '../../state'
import { esc } from '../../ui'

export interface AchievementItem {
  id: number
  title: string
  description: string
  percent: number
  unlocked: boolean
  tier: string
  gamerscore: number
  maxValue: number
  currentValue: number
  masked: boolean
}

export interface AchievementsSnapshot {
  hasProgressFile: boolean
  customCatalogLoaded: boolean
  unlocked: number
  baseTotal: number
  gamerscore: number
  maxGamerscore: number
  platinumUnlocked: boolean
  items: AchievementItem[]
}

type Filter = 'all' | 'unlocked' | 'locked'

let filter: Filter = 'all'
let snapshot: AchievementsSnapshot | null = null
let loading = false
let loadedDir: string | null = null
let pendingDir: string | null = null
let requestToken = 0

function effectiveDataDir(): string {
  return state.config?.paths?.dataDir || state.boot?.platform?.dataDir || ''
}

function renderList(): string {
  const current = effectiveDataDir()
  if (loading && pendingDir === current && (!snapshot || loadedDir !== current)) {
    return `<div class="empty-state" role="status">${tx('Loading achievement history…')}</div>`
  }
  if (!snapshot || loadedDir !== current) {
    return `<div class="empty-state" role="status">${tx('No local achievement data available yet.')}</div>`
  }
  const items = snapshot.items.filter(item => {
    if (filter === 'unlocked') return item.unlocked
    if (filter === 'locked') return !item.unlocked
    return true
  })
  const rows = items.length
    ? items.map(item => {
        const title = item.masked ? t('Secret achievement') : item.title
        const desc = item.masked ? t('Details appear when you unlock this achievement.') : item.description
        const status = item.unlocked ? t('Unlocked')
          : item.percent === 0 ? t('Locked')
          : !item.masked && item.maxValue > 1 ? `${item.currentValue}/${item.maxValue} · ${item.percent}%`
          : `${item.percent}%`
        const tierClass = esc(item.tier.toLowerCase())
        const score = item.masked ? '' : `<span class="ach-score">${esc(item.tier)} · ${item.gamerscore} G</span>`
        return `<div class="ach-row${item.unlocked ? ' is-unlocked' : ''}${item.masked ? ' is-secret' : ''}">
          <div class="ach-main">
            <div class="ach-title-line">
              <span class="ach-title">${esc(title)}</span>
              ${score}
            </div>
            <p class="ach-desc">${esc(desc)}</p>
          </div>
          <div class="ach-status">
            <span class="ach-pill tier-${tierClass}">${esc(status)}</span>
          </div>
        </div>`
      }).join('')
    : `<div class="empty-state" role="status">${tx('No achievements match this filter.')}</div>`

  return `
    <div class="ach-summary">
      <div class="ach-stats">
        <strong>${snapshot.unlocked}/${snapshot.baseTotal}</strong>
        <span>${tx('unlocked')}</span>
        <span class="ach-sep">·</span>
        <strong>${snapshot.gamerscore}/${snapshot.maxGamerscore} G</strong>
        ${snapshot.customCatalogLoaded ? `<span class="ach-badge">${tx('Custom catalog')}</span>` : ''}
      </div>
      <div class="ach-filters" role="group" aria-label="${tx('Filter achievements')}">
        ${(['all', 'unlocked', 'locked'] as const).map(kind => {
          const label = kind === 'all' ? 'All' : kind === 'unlocked' ? 'Unlocked' : 'Locked'
          return `<button type="button" class="btn sm${filter === kind ? ' primary' : ' ghost'}" data-ach-filter="${kind}" aria-pressed="${filter === kind}">${tx(label)}</button>`
        }).join('')}
        <button type="button" class="btn sm ghost" data-ach-refresh="1">${tx('Refresh')}</button>
      </div>
    </div>
    ${!snapshot.hasProgressFile ? `<p class="setting-desc ach-note">${tx('Enable Offline achievements in Display settings to track local progress during play.')}</p>` : ''}
    <div class="ach-list">${rows}</div>`
}

function paintHost(): void {
  const host = el('achievements-history-body')
  if (!host) return
  host.innerHTML = renderList()
  host.onclick = event => {
    const target = event.target as Element | null
    const filterBtn = target?.closest<HTMLButtonElement>('[data-ach-filter]')
    if (filterBtn) {
      filter = (filterBtn.dataset.achFilter as Filter) ?? 'all'
      paintHost()
      return
    }
    if (target?.closest('[data-ach-refresh]')) {
      void refreshAchievements(true)
    }
  }
}

export function renderAchievementsSection(): string {
  return `<div class="ach-view" id="achievements-history-body">${renderList()}</div>`
}

export async function refreshAchievements(force = false): Promise<void> {
  const dataDir = effectiveDataDir()
  if (pendingDir !== dataDir) {
    ++requestToken
    pendingDir = null
    loading = false
  }
  if (loadedDir !== dataDir) {
    snapshot = null
    loadedDir = null
  }
  if (!dataDir || (!force && (loading || snapshot))) {
    paintHost()
    return
  }
  const token = ++requestToken
  pendingDir = dataDir
  loading = true
  paintHost()
  try {
    const next = await invoke<AchievementsSnapshot | null>('load_achievements', { dataDir })
    if (token !== requestToken || effectiveDataDir() !== dataDir) return
    snapshot = next
    loadedDir = dataDir
  } catch {
    if (token !== requestToken || effectiveDataDir() !== dataDir) return
    snapshot = null
    loadedDir = null
  } finally {
    if (token === requestToken) {
      pendingDir = null
      loading = false
      paintHost()
    }
  }
}
