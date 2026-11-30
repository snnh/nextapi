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
import { computed, effectScope, ref, watch, type EffectScope } from 'vue'
import dayjs from 'dayjs'
import { useRoute, useRouter } from 'vue-router'
import { todayRange } from '@/utils/format'

export type RangePreset = 'today' | '7d' | '30d' | '90d' | 'all' | 'custom'
export type TriState = '' | 'true' | 'false'

/** 两段共用的筛选键（URL query 名） */
export const SHARED_FILTER_KEYS = [
  'from_ts',
  'to_ts',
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
]

/** 默认时间范围：今天 00:00 ~ 现在 */
function defaultRange(): [Date, Date] {
  const [s, e] = todayRange()
  return [new Date(s), new Date(e)]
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
/** 共享筛选变化的广播计数（两段据此各自重载） */
const sharedTick = ref(0)
/** 「重置」计数：两段据此清空各自的段内筛选（request_id / 维度等） */
const resetNonce = ref(0)
/** URL 恢复只做一次（两段都会调 useUsageFilters） */
let restored = false
/** 待触发的防抖广播（手动「查询」会取消它，避免一次点击触发两次加载） */
let tickTimer: ReturnType<typeof setTimeout> | null = null
/** 脱离组件生命周期的监听作用域：两段组件卸载后仍保留，重新进入页面继续联动。 */
let filterScope: EffectScope | null = null

function applyPreset(v: string | number | boolean | undefined) {
  const preset = typeof v === 'string' ? (v as RangePreset) : 'today'
  rangePreset.value = preset
  if (preset === 'custom') return
  programmaticRange = true
  if (preset === 'all') range.value = null
  else if (preset === 'today') range.value = [dayjs().startOf('day').toDate(), dayjs().toDate()]
  else {
    const days = preset === '7d' ? 7 : preset === '30d' ? 30 : 90
    range.value = [dayjs().subtract(days, 'day').toDate(), dayjs().toDate()]
  }
  void Promise.resolve().then(() => {
    programmaticRange = false
  })
}

watch(
  range,
  () => {
    if (!programmaticRange) rangePreset.value = 'custom'
  },
  { deep: true },
)

/** 共享筛选 → URL query 片段（空值省略） */
function sharedQuery(): Record<string, string> {
  const q: Record<string, string> = {}
  if (range.value) {
    q.from_ts = dayjs(range.value[0]).toISOString()
    q.to_ts = dayjs(range.value[1]).toISOString()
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

  if (!restored) {
    restored = true
    const qv = (k: string): string => {
      const v = route.query[k]
      if (Array.isArray(v)) return v[0] ?? ''
      return typeof v === 'string' ? v : ''
    }
    const from = qv('from_ts')
    const to = qv('to_ts')
    if (from && to) {
      const d1 = new Date(from)
      const d2 = new Date(to)
      if (!Number.isNaN(d1.getTime()) && !Number.isNaN(d2.getTime())) {
        range.value = [d1, d2]
        rangePreset.value = 'custom'
      }
    } else if (qv('all') === '1') {
      range.value = null
      rangePreset.value = 'all'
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
        () => {
          if (tickTimer) clearTimeout(tickTimer)
          tickTimer = setTimeout(() => {
            tickTimer = null
            sharedTick.value += 1
          }, 400)
        },
        { deep: true },
      )
    })
  }

  const activeCount = computed(
    () =>
      [model.value, keyId.value, upstreamId.value, statusGroup.value, streamOpt.value, degradedOpt.value]
        .filter((v) => v !== '').length + (rangePreset.value !== 'today' ? 1 : 0),
  )

  /**
   * 合并写入 URL：保留未知键（另一段的专属参数），只覆盖共享键与 `extra`。
   * `extra` 里值为 undefined/'' 的键会被删除。
   */
  function syncUrl(extra: Record<string, string | number | undefined> = {}) {
    const q: Record<string, string> = {}
    for (const [k, v] of Object.entries(route.query)) {
      if (typeof v === 'string') q[k] = v
    }
    for (const k of SHARED_FILTER_KEYS) delete q[k]
    Object.assign(q, sharedQuery())
    for (const [k, v] of Object.entries(extra)) {
      if (v === undefined || v === '') delete q[k]
      else q[k] = String(v)
    }
    if (canonical(q) === canonical(route.query)) return
    router.replace({ path: route.path, query: q, hash: route.hash })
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
    resetSharedFilters,
    syncUrl,
    activeCount,
    /** 共享条件变化广播计数：两段 watch 它触发重载 */
    tick: sharedTick,
    /** 「重置」计数：段内筛选据此清空 */
    resetNonce,
    /** 立即广播（点「查询」时用，跳过防抖并取消排队中的那次） */
    bump: () => {
      if (tickTimer) {
        clearTimeout(tickTimer)
        tickTimer = null
      }
      sharedTick.value += 1
    },
  }
}