// 格式化工具：时间/金额/百分比/字节/时长
import dayjs from 'dayjs'

/** null/undefined/空 → '-'；否则本地化 YYYY-MM-DD HH:mm:ss */
export function fmtTime(iso?: string | null): string {
  if (!iso) return '-'
  const d = dayjs(iso)
  return d.isValid() ? d.format('YYYY-MM-DD HH:mm:ss') : '-'
}

/**
 * 紧凑时间（日志列表、「更新于」等场景）：今年省略年份（MM-DD HH:mm:ss），
 * 跨年补年份并压缩到分钟（YYYY-MM-DD HH:mm），避免窄列被挤爆；
 * 需要完整时间时由调用方放在 title 里（完整格式见 fmtTime）。
 */
export function fmtLogTime(iso?: string | null): string {
  if (!iso) return '-'
  const d = dayjs(iso)
  if (!d.isValid()) return '-'
  return d.year() === dayjs().year() ? d.format('MM-DD HH:mm:ss') : d.format('YYYY-MM-DD HH:mm')
}

/** Decimal 字符串 → 展示（截断 6 位？后端已按 display_precision 舍入；此处仅格式化千分位） */
export function fmtMoney(v?: string | number | null): string {
  if (v === null || v === undefined || v === '') return '-'
  const n = typeof v === 'number' ? v : Number(v)
  if (Number.isNaN(n)) return String(v)
  return n.toLocaleString('zh-CN', { maximumFractionDigits: 6 })
}

/** 百分比 0.95 → 95.00% */
export function fmtPct(v?: number | null): string {
  if (v === null || v === undefined) return '-'
  return `${(v * 100).toFixed(2)}%`
}

/**
 * 可为空的百分比（如缓存命中率）：分母为 0 时后端给 null → '-'，不误报 0%。
 * 与 fmtPct 的区别仅在于允许 null/undefined 占位（语义本就一致，统一走同一实现）。
 */
export function fmtPctOrNull(v: number | null | undefined): string {
  return v === null || v === undefined ? '-' : fmtPct(v)
}

/** 整数千分位 */
export function fmtInt(v?: number | null): string {
  if (v === null || v === undefined) return '-'
  return v.toLocaleString('zh-CN')
}

/**
 * Token 数量展示：
 * - < 1M：完整数字 + 千分位（999,999）
 * - ≥ 1M：`X.XXX M`（严格保留 3 位小数，1,000,000 → 1.000 M）
 * - ≥ 1T：`X.XXX T`
 * 只用于展示；CSV 导出必须用原始整数。
 */
export function fmtTokens(v?: number | null): string {
  if (v === null || v === undefined) return '-'
  const n = typeof v === 'number' ? v : Number(v)
  if (Number.isNaN(n)) return String(v)
  const abs = Math.abs(n)
  if (abs < 1e6) return n.toLocaleString('zh-CN')
  const unit = abs >= 1e12 ? 'T' : 'M'
  const div = unit === 'T' ? 1e12 : 1e6
  return `${(n / div).toFixed(3)} ${unit}`
}

/** 字节人性化 */
export function fmtBytes(b?: number | null): string {
  if (b === null || b === undefined) return '-'
  if (b < 1024) return `${b} B`
  const units = ['KB', 'MB', 'GB', 'TB']
  let v = b
  let i = -1
  do {
    v /= 1024
    i += 1
  } while (v >= 1024 && i < units.length - 1)
  return `${v.toFixed(1)} ${units[i]}`
}

/** 毫秒时长（<1s 显示 ms，其余 s） */
export function fmtDur(ms?: number | null): string {
  if (ms === null || ms === undefined) return '-'
  if (ms < 1000) return `${ms} ms`
  return `${(ms / 1000).toFixed(1)} s`
}

/** 秒 → 运行时长：秒/分钟/小时/天，保留最高两级 */
export function fmtUptime(secs: number): string {
  if (secs < 60) return `${Math.floor(secs)} 秒`
  if (secs < 3600) return `${Math.floor(secs / 60)} 分钟`
  if (secs < 86400) return `${Math.floor(secs / 3600)} 小时 ${Math.floor((secs % 3600) / 60)} 分`
  return `${Math.floor(secs / 86400)} 天 ${Math.floor((secs % 86400) / 3600)} 小时`
}

/** 本地 00:00 起当天 ISO；用于默认「今天」区间 */
export function todayRange(): [string, string] {
  const start = dayjs().startOf('day')
  return [start.toISOString(), dayjs().toISOString()]
}
