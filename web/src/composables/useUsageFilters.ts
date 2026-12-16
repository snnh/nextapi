// ============================================================================
// 用量页两段（用量统计 / 请求日志）共享的筛选状态
//
// 两段在同一页面（/usage），筛选条件必须一致且联动：
// - 状态是模块级单例，任一段改动 → 另一段立刻看到同一份值；
// - 共享键写入 URL 时做「合并」而非覆盖，两段各写自己的专属键不会互相清空；
// - 共享键变化后统一广播（防抖），两段各自重新加载。
//
// 共享键（两段都能筛）：时间区间、模型、密钥、上游、结果、流式、降级。
// 段内专属：统计的币种/分组维度/指标，日志的 request_id/精确状态码/分页。
// ============================================================================
import { computed, effectScope, nextTick, ref, watch, type EffectScope } from 'vue'
import dayjs from 'dayjs'
import { useRoute, useRouter } from 'vue-router'
import { todayRange } from '@/utils/format'

export type RangePreset = 'today' | '7d' | '30d' | '90d' | '1y' | 'all' | 'custom'
type RollingPreset = Exclude<RangePreset, 'all' | 'custom'>
export type TriState = '' | 'true' | 'false'

/** 两段共用的筛选键（URL query 名） */
const SHARED_FILTER_KEYS = [
  'from_ts',
  'to_ts',
  'range_preset',
  'model',
  'key_id',
  'upstream_id',
  'status_group',
  'stream',
  'degraded',
  'all',
] as const

/** 结果分组白名单（与后端 /api/logs、/api/stats 一致） */
export const STATUS_GROUP_OPTIONS = [
  { label: '成功', value: 'success' },
  { label: '客户端错误', value: '4xx' },
  { label: '服务端错误', value: '5xx' },
  { label: '限流 429', value: '429' },
  { label: '已降级', value: 'degraded' },
]

/** 时间快捷项（两段共用，含「昨天」） */
export const TIME_SHORTCUTS = [
  { text: '今天', value: () => [dayjs().startOf('day').toDate(), dayjs().toDate()] },
  {
    text: '昨天',
    value: () => [
      dayjs().startOf('day').subtract(1, 'day').toDate(),
      dayjs().endOf('day').subtract(1, 'day').toDate(),
    ],
  },
  { text: '近 7 天', value: () => [dayjs().subtract(7, 'day').toDate(), dayjs().toDate()] },
  { text: '近 30 天', value: () => [dayjs().subtract(30, 'day').toDate(), dayjs().toDate()] },
  { text: '近 90 天', value: () => [dayjs().subtract(90, 'day').toDate(), dayjs().toDate()] },
  { text: '近一年', value: () => [dayjs().subtract(365, 'day').toDate(), dayjs().toDate()] },
]

/** 默认时间范围：今天 00:00 ~ 现在 */
function defaultRange(): [Date, Date] {
  const [s, e] = todayRange()
  return [new Date(s), new Date(e)]
}

/** 滚动区间预设：结束时间应随当前时间推进，而不是停在切换预设的那一刻。 */
const ROLLING_PRESETS: readonly RollingPreset[] = ['today', '7d', '30d', '90d', '1y']

function isRollingPreset(preset: RangePreset): preset is RollingPreset {
  return (ROLLING_PRESETS as readonly string[]).includes(preset)
}

/** 按预设计算当前应有的区间（结束时间恒为 now）。 */
function presetRange(preset: RollingPreset): [Date, Date] {
  const now = dayjs()
  if (preset === 'today') {
    return [now.startOf('day').toDate(), now.toDate()]
  }
  const days = preset === '7d' ? 7 : preset === '30d' ? 30 : preset === '90d' ? 90 : 365
  return [now.subtract(days, 'day').toDate(), now.toDate()]
}

/**
 * 日期选择器快捷项（「今天 / 近 7 天…」）会直接写 range，不会调用 applyPreset。
 * 若选中的区间与某个滚动预设一致，恢复其滚动语义；否则才是 custom。
 * 2 分钟容差用于吸收日期控件对秒的截断。
 */
function matchRollingPreset(value: [Date, Date] | null): RangePreset | null {
  if (!value) return null
  for (const preset of ROLLING_PRESETS) {
    const [start, end] = presetRange(preset)
    if (
      Math.abs(value[0].getTime() - start.getTime()) <= 120_000 &&
      Math.abs(value[1].getTime() - end.getTime()) <= 120_000
    ) {
      return preset
    }
  }
  return null
}

// —— 模块级单例状态 ——
const range = ref<[Date, Date] | null>(defaultRange())
const rangePreset = ref<RangePreset>('today')
const model = ref('')
const keyId = ref('')
const upstreamId = ref('')
const statusGroup = ref('')
const streamOpt = ref<TriState>('')
const degradedOpt = ref<TriState>('')
/** 由预设改动引起的区间变化不反推为 custom */
let programmaticRange = false
/** 手动推进滚动区间时，抑制 range watcher 再排一次广播（调用方已自行重载）。 */
let skipNextRangeWatch = false
/** 共享筛选变化的广播计数（两段据此各自重载，日志段回第 1 页） */
const sharedTick = ref(0)
/** 滚动区间推进计数（每分钟/切回页面）：两段只重载、不回第 1 页、不重置段内选项 */
const rollingTick = ref(0)
/** 日志段专属条件数（request_id / 精确状态码）：用于顶部重置按钮与条件计数 */
const logFilterCount = ref(0)
/** 「重置」计数：两段据此清空各自的段内筛选（request_id / 维度等） */
const resetNonce = ref(0)
/** 待触发的防抖广播（手动「查询」会取消它，避免一次点击触发两次加载） */
let tickTimer: ReturnType<typeof setTimeout> | null = null
/** bump() 后同一 tick 内 watcher flush 触发的广播应被抑制（否则会多打一轮请求） */
let suppressWatchBroadcast = false
/** 脱离组件生命周期的监听作用域：两段组件卸载后仍保留，重新进入页面继续联动。 */
let filterScope: EffectScope | null = null
/** 待写入 URL 的合并快照：同一路由 query 下两段连续 syncUrl 时避免互相覆盖专属键 */
let pendingNavQuery: Record<string, string> | null = null
/** 上次同步时的 route.query 规范化键，用于识别外部/完成后的 query 变化 */
let lastSyncedRouteKey = ''

function applyPreset(v: string | number | boolean | undefined) {
  const preset = typeof v === 'string' ? (v as RangePreset) : 'today'
  rangePreset.value = preset
  if (preset === 'custom') return
  programmaticRange = true
  if (preset === 'all') range.value = null
  else range.value = presetRange(preset)
  void nextTick(() => {
    programmaticRange = false
  })
}

/**
 * 把当前滚动预设的区间推进到 now（today/7d/30d/90d/1y）。
 *
 * - 返回 true 表示区间确实发生变化，调用方通常需要重载；
 * - `broadcast=true`（默认）由共享 watcher 防抖广播；
 * - `broadcast=false` 供「刷新」按钮使用：调用方紧接着自己加载，避免 400ms 后重复请求。
 * - custom/all 不动；页面不可见时不要调用（由页面定时器判断）。
 */
function refreshRollingRange(broadcast = true): boolean {
  const preset = rangePreset.value
  if (!isRollingPreset(preset) || !range.value) return false
  const next = presetRange(preset)
  const prev = range.value
  // 60s 定时器可能在同一毫秒附近触发；没有必要为亚秒级推进重复查询。
  if (
    Math.abs(next[1].getTime() - prev[1].getTime()) < 1_000 &&
    Math.abs(next[0].getTime() - prev[0].getTime()) < 1_000
  ) {
    return false
  }
  programmaticRange = true
  // 区间推进是程序化刷新，不应走「筛选条件变化」广播（那会把日志分页打回第 1 页）
  skipNextRangeWatch = true
  range.value = next
  void nextTick(() => {
    programmaticRange = false
    skipNextRangeWatch = false
  })
  if (broadcast) rollingTick.value += 1
  return true
}

watch(
  range,
  () => {
    if (programmaticRange) return
    // 清空区间 = 全部时间（sharedQuery 输出 all=1），预设必须同步为 'all'，
    // 否则 UI 会显示「自定义」而实际查询的是全部时间。
    rangePreset.value = range.value ? (matchRollingPreset(range.value) ?? 'custom') : 'all'
  },
)

/** 共享筛选 → URL query 片段（空值省略） */
function sharedQuery(): Record<string, string> {
  const q: Record<string, string> = {}
  if (range.value) {
    q.from_ts = dayjs(range.value[0]).toISOString()
    q.to_ts = dayjs(range.value[1]).toISOString()
    // 保存「今日/近 N 天」的滚动语义；若只存日期，刷新后会被当成 custom 并冻结结束时间。
    if (isRollingPreset(rangePreset.value)) q.range_preset = rangePreset.value
  } else {
    // 全部时间：区间为空，用显式标记，刷新/分享后仍能还原
    q.all = '1'
  }
  if (model.value) q.model = model.value
  if (keyId.value) q.key_id = keyId.value
  if (upstreamId.value) q.upstream_id = upstreamId.value
  if (statusGroup.value) q.status_group = statusGroup.value
  if (streamOpt.value) q.stream = streamOpt.value
  if (degradedOpt.value) q.degraded = degradedOpt.value
  return q
}

/** 规范化 query 用于比较（键排序、忽略空值） */
function canonical(q: Record<string, unknown>): string {
  return Object.keys(q)
    .filter((k) => q[k] !== undefined && q[k] !== null && q[k] !== '')
    .sort()
    .map((k) => {
      const v = q[k]
      const val = Array.isArray(v) ? v[0] : v
      return `${k}=${String(val)}`
    })
    .join('&')
}

function resetSharedFilters() {
  range.value = defaultRange()
  rangePreset.value = 'today'
  model.value = ''
  keyId.value = ''
  upstreamId.value = ''
  statusGroup.value = ''
  streamOpt.value = ''
  degradedOpt.value = ''
  resetNonce.value += 1
}

/**
 * 用量页共享筛选。
 *
 * 调用即可读写同一份状态；`syncUrl(extra)` 合并写入 URL（保留其它键），
 * `tick` 在共享条件变化后自增，两段各自 watch 它重新加载。
 */
export function useUsageFilters() {
  const route = useRoute()
  const router = useRouter()

  /** 从当前 URL query 恢复共享条件；无共享参数时回落默认（不沿用上次离开时的单例状态） */
  function syncFromRouteOnEnter() {
    pendingNavQuery = null
    lastSyncedRouteKey = ''
    if (tickTimer) {
      clearTimeout(tickTimer)
      tickTimer = null
    }
    // 恢复/重置触发的 ref 变化不应再排一轮筛选广播（页面挂载会自行加载首屏）
    suppressWatchBroadcast = true
    void nextTick(() => {
      suppressWatchBroadcast = false
    })
    logFilterCount.value = 0

    const qv = (k: string): string => {
      const v = route.query[k]
      if (Array.isArray(v)) return v[0] ?? ''
      return typeof v === 'string' ? v : ''
    }
    const hasSharedQuery = SHARED_FILTER_KEYS.some((k) => qv(k) !== '')
    if (!hasSharedQuery) {
      resetSharedFilters()
      return
    }

    const from = qv('from_ts')
    const to = qv('to_ts')
    const preset = qv('range_preset')
    if (isRollingPreset(preset as RangePreset)) {
      // URL 显式记录滚动预设：刷新/分享后仍按当前时间推进，不冻结在分享时的结束时间。
      rangePreset.value = preset as RangePreset
      range.value = presetRange(preset as RollingPreset)
    } else if (from && to) {
      const d1 = new Date(from)
      const d2 = new Date(to)
      if (!Number.isNaN(d1.getTime()) && !Number.isNaN(d2.getTime())) {
        range.value = [d1, d2]
        // 兼容旧链接：若日期正好是某个滚动预设，恢复滚动语义。
        rangePreset.value = matchRollingPreset(range.value) ?? 'custom'
      } else {
        resetSharedFilters()
        return
      }
    } else if (qv('all') === '1') {
      range.value = null
      rangePreset.value = 'all'
    } else {
      // 只带模型/密钥等条件、没有时间参数：时间回落默认今天
      range.value = defaultRange()
      rangePreset.value = 'today'
    }
    model.value = qv('model')
    keyId.value = qv('key_id')
    upstreamId.value = qv('upstream_id')
    const sg = qv('status_group')
    statusGroup.value = STATUS_GROUP_OPTIONS.some((o) => o.value === sg) ? sg : ''
    const st = qv('stream')
    streamOpt.value = st === 'true' || st === 'false' ? st : ''
    const dg = qv('degraded')
    degradedOpt.value = dg === 'true' || dg === 'false' ? dg : ''
  }

  if (!filterScope) {
    filterScope = effectScope(true)
    // 在 restore 之后安装，避免首屏 URL 还原触发的 ref 变更多打一轮请求。
    filterScope.run(() => {
      watch(
        [range, rangePreset, model, keyId, upstreamId, statusGroup, streamOpt, degradedOpt],
        (next, prev) => {
          if (suppressWatchBroadcast) {
            suppressWatchBroadcast = false
            return
          }
          if (skipNextRangeWatch) {
            skipNextRangeWatch = false
            // 只吞掉程序化推进 range 这一次；若同一 flush 内用户又改了其它
            // 筛选条件，仍要广播，否则会少一次自动刷新。
            const onlyRangeChanged =
              next[0] !== prev[0] &&
              next.slice(1).every((v, i) => v === prev[i + 1])
            if (onlyRangeChanged) return
          }
          if (tickTimer) clearTimeout(tickTimer)
          tickTimer = setTimeout(() => {
            tickTimer = null
            sharedTick.value += 1
          }, 400)
        },
      )
    })
  }

  const activeCount = computed(
    () =>
      [model.value, keyId.value, upstreamId.value, statusGroup.value, streamOpt.value, degradedOpt.value]
        .filter((v) => v !== '').length + (rangePreset.value !== 'today' ? 1 : 0),
  )
  /** 共享条件 + 日志段专属条件（request_id / 精确状态码）总数 */
  const totalActiveCount = computed(() => activeCount.value + logFilterCount.value)

  /**
   * 合并写入 URL：保留未知键（另一段的专属参数），只覆盖共享键与 `extra`。
   * `extra` 里值为 undefined/'' 的键会被删除。
   */
  function syncUrl(extra: Record<string, string | number | undefined> = {}) {
    const routeKey = canonical(route.query)
    // 路由 query 发生外部变化（浏览器前进/后退、导航完成）时，旧的待写入缓冲失效
    if (routeKey !== lastSyncedRouteKey) {
      pendingNavQuery = null
      lastSyncedRouteKey = routeKey
    }
    let q: Record<string, string>
    if (pendingNavQuery) {
      // 同一 flush 内另一段刚写了自己的专属键：基于待写入快照继续合并
      q = { ...pendingNavQuery }
    } else {
      q = {}
      for (const [k, v] of Object.entries(route.query)) {
        if (typeof v === 'string') q[k] = v
      }
    }
    for (const k of SHARED_FILTER_KEYS) delete q[k]
    Object.assign(q, sharedQuery())
    for (const [k, v] of Object.entries(extra)) {
      if (v === undefined || v === '') delete q[k]
      else q[k] = String(v)
    }
    const nextKey = canonical(q)
    if (pendingNavQuery && nextKey === canonical(pendingNavQuery)) return
    if (!pendingNavQuery && nextKey === routeKey) return
    pendingNavQuery = q
    void router.replace({ path: route.path, query: q, hash: route.hash })
  }

  return {
    range,
    rangePreset,
    model,
    keyId,
    upstreamId,
    statusGroup,
    streamOpt,
    degradedOpt,
    applyPreset,
    refreshRollingRange,
    resetSharedFilters,
    syncUrl,
    activeCount,
    totalActiveCount,
    /** 日志段专属条件数（由 LogsSection 同步） */
    logFilterCount,
    /** 共享条件变化广播计数：两段 watch 它触发重载 */
    tick: sharedTick,
    /** 滚动区间推进计数：两段 watch 它只重载数据 */
    rollingTick,
    /** 进入 /usage 时按 URL 恢复共享条件；无共享参数回落默认 */
    syncFromRouteOnEnter,
    /** 「重置」计数：段内筛选据此清空 */
    resetNonce,
    /** 立即广播（点「查询」时用，跳过防抖并取消排队中的那次） */
    bump: () => {
      if (tickTimer) {
        clearTimeout(tickTimer)
        tickTimer = null
      }
      // 本 tick 内由 ref 变化排队的 watcher flush 不应再排一次防抖广播
      suppressWatchBroadcast = true
      void nextTick(() => {
        suppressWatchBroadcast = false
      })
      sharedTick.value += 1
    },
  }
}