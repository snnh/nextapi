// 常量表：协议/单位/币种等中英映射与选项（已冻结）
import type { PriceUnit, ProtocolName, QuotaUnit, QuotaWindow } from '@/api/types'

// —— 协议 ——
/**
 * 协议唯一事实源：wire 值 → { label: 完整名（配置/上游/路由表单），short: 简写（日志/统计维度） }。
 * 下方 PROTOCOL_LABELS / PROTOCOL_IN_LABELS 均由本表派生：新增协议只改这里，避免两张表分叉。
 */
const PROTOCOL_META: Record<ProtocolName, { label: string; short: string }> = {
  openai_chat: { label: 'OpenAI Chat', short: 'Chat' },
  openai_responses: { label: 'OpenAI Responses', short: 'Responses' },
  anthropic: { label: 'Anthropic Messages', short: 'Anthropic' },
  gemini: { label: 'Gemini', short: 'Gemini' },
  images_openai: { label: '图片 · OpenAI', short: '图片·OpenAI' },
  images_gemini: { label: '图片 · Gemini', short: '图片·Gemini' },
  images_dashscope_sync: { label: '图片 · 阿里云同步', short: '图片·阿里云同步' },
  images_dashscope_async: { label: '图片 · 阿里云异步', short: '图片·阿里云异步' },
}

/** 协议取值顺序（与 PROTOCOL_META 声明顺序一致，下拉项顺序依赖它） */
const PROTOCOL_NAMES = Object.keys(PROTOCOL_META) as ProtocolName[]

/** 协议完整中文名（上游/路由/优先级表单用） */
export const PROTOCOL_LABELS = Object.fromEntries(
  PROTOCOL_NAMES.map((p): [string, string] => [p, PROTOCOL_META[p].label]),
) as Record<ProtocolName, string>

export const PROTOCOL_OPTIONS: { value: ProtocolName; label: string }[] = PROTOCOL_NAMES.map(
  (v) => ({ value: v, label: PROTOCOL_LABELS[v] }),
)

export const STANDARD_PROTOCOLS: ProtocolName[] = ['openai_chat', 'openai_responses', 'anthropic', 'gemini']

/** 标准协议默认优先级（后端缺省） */
export const DEFAULT_PRIORITY: ProtocolName[] = ['openai_chat', 'anthropic', 'gemini', 'openai_responses']

export const PROTOCOL_LABEL = (p: string): string =>
  PROTOCOL_LABELS[p as ProtocolName] ?? p

// —— 计价单位 ——
const UNIT_LABELS: Record<PriceUnit, string> = {
  token_in: '输入 token（每 1M）',
  token_out: '输出 token（每 1M）',
  token_cache_write: '缓存写入（每 1M）',
  token_cache_read: '缓存读取（每 1M）',
  image: '图片（每张）',
  video_second: '视频（每秒）',
}

export const UNIT_OPTIONS: { value: PriceUnit; label: string }[] = (
  Object.keys(UNIT_LABELS) as PriceUnit[]
).map((v) => ({ value: v, label: UNIT_LABELS[v] }))

export const UNIT_SHORT: Record<PriceUnit, string> = {
  token_in: '输入',
  token_out: '输出',
  token_cache_write: '缓存写',
  token_cache_read: '缓存读',
  image: '图片',
  video_second: '视频秒',
}

export const UNIT_LABEL = (u: string): string => UNIT_LABELS[u as PriceUnit] ?? u

// —— 币种 ——
export const CURRENCIES = ['CNY', 'USD'] as const

/** 统计指标释义（仪表盘与统计页共用一个来源） */
export const STAT_LABEL_TIPS = {
  requests: '区间内的请求总数',
  success: '状态码小于 400 的请求占比',
  tokens: '输入 + 输出 + 缓存读 + 缓存写，与配额口径一致',
  cost: '按所选币种折算；无定价规则的请求不计入',
} as const

// —— 配额 ——
export const QUOTA_UNIT_LABELS: Record<QuotaUnit, string> = {
  tokens: 'Token 数',
  cost_cny: '成本（CNY）',
  cost_usd: '成本（USD）',
}

export const QUOTA_WINDOW_LABELS: Record<QuotaWindow, string> = {
  daily: '每天',
  monthly: '每月',
  total: '累计',
}

// —— 星期（mon..sun ↔ 中文），分段时间条件用 ——
export const WEEKDAYS: { value: string; label: string }[] = [
  { value: 'mon', label: '一' },
  { value: 'tue', label: '二' },
  { value: 'wed', label: '三' },
  { value: 'thu', label: '四' },
  { value: 'fri', label: '五' },
  { value: 'sat', label: '六' },
  { value: 'sun', label: '日' },
]

/** 上游 kind 建议选项（后端不做白名单校验，仅为表单引导） */
export const UPSTREAM_KINDS = [
  'openai_compatible',
  'openai',
  'anthropic',
  'gemini',
  'google',
  'aliyun',
  'baidu',
  'kimi',
  'tencent',
  'zhipu',
  'volcano',
  'openrouter',
  'zenmux',
  'deepseek',
  'minimax',
  'codex',
  'devin',
  'custom',
]

/** 代理类型 */
export const PROXY_KINDS = [
  { value: 'http', label: 'HTTP' },
  { value: 'https', label: 'HTTPS' },
  { value: 'socks5', label: 'SOCKS5' },
]

/** 维度键建议 key（图片/视频价格维度） */
export const DIMENSION_KEY_HINTS = ['image_size', 'width', 'height', 'resolution', 'task_type']

// —— stats ——
/** 时间预设 → 展示文案（筛选下拉与移动端摘要条共用） */
export const RANGE_PRESET_LABELS: Record<string, string> = {
  today: '今日',
  '7d': '近 7 天',
  '30d': '近 30 天',
  '90d': '近 90 天',
  '1y': '近一年',
  all: '全部时间',
  custom: '自定义区间',
}

export const DIMENSION_OPTIONS = [
  { value: '', label: '不分组（总量）' },
  { value: 'model', label: '按模型' },
  { value: 'key', label: '按 Key' },
  { value: 'upstream', label: '按上游' },
  { value: 'protocol', label: '按协议' },
] as const

/** protocol_in wire 值 → 简写展示名（日志/统计维度用），由 PROTOCOL_META 派生 */
export const PROTOCOL_IN_LABELS: Record<string, string> = Object.fromEntries(
  PROTOCOL_NAMES.map((p): [string, string] => [p, PROTOCOL_META[p].short]),
)

// —— 状态码语义 ——
export function statusType(s: number): 'success' | 'warning' | 'danger' | 'info' {
  if (s < 400) return 'success'
  if (s < 500) return 'warning'
  return 'danger'
}

/** Devin CLI 环境模拟：官方 <system_info> 模板（实测形态；{变量} 运行时替换） */
export const DEVIN_DEFAULT_SYSTEM_INFO = `<system_info>
The following information is automatically generated context about your current environment.
Current workspace directories:
  {cwd} (cwd)

Platform: {platform}
OS Version: {os_version}
Today's date: {weekday}, {date}
</system_info>`

/** Devin system_info 可用变量（内置；同名可被请求头 X-System-Info-* / metadata 覆盖） */
export const DEVIN_SYSTEM_INFO_VARS = [
  'cwd',
  'platform',
  'os_version',
  'date',
  'weekday',
  'datetime',
  'hostname',
  'arch',
  'model',
  'model_display',
  'gateway_version',
]
