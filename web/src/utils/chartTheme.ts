/** 指标语义色：统计卡 / 趋势图按指标取色，保证「同一个指标 = 同一个颜色」 */
export interface ChartMetricColors {
  requests: string
  success: string
  tokens: string
  cost: string
  cache: string
  hit: string
}

export interface ChartTheme {
  palette: string[]
  axis: string
  split: string
  tooltipBg: string
  tooltipBorder: string
  tooltipText: string
  loadingMask: string
  metric: ChartMetricColors
}

/** 兜底常量（与 theme.css 的浅色取值一致，仅 SSR/取不到变量时使用） */
const FALLBACK: ChartTheme = {
  palette: ['#2fa45e', '#7d6238', '#4f6b8a', '#96424a', '#6b5d73', '#8a7a4a', '#3e7e83', '#5c6b73'],
  axis: '#667085',
  split: '#e3e6eb',
  tooltipBg: '#ffffff',
  tooltipBorder: '#e3e6eb',
  tooltipText: '#1a1a1a',
  loadingMask: 'rgba(255,255,255,.78)',
  metric: {
    // 与 theme.css 一致：requests=chart-1 / success=chart-7 / tokens=chart-3 /
    // cost=chart-2 / cache=chart-5 / hit=chart-6
    requests: '#2fa45e',
    success: '#3e7e83',
    tokens: '#4f6b8a',
    cost: '#7d6238',
    cache: '#6b5d73',
    hit: '#8a7a4a',
  },
}

/** 指标 → 兜底色（顺序与 ChartMetricColors 字段一致） */
const METRIC_FALLBACK: [keyof ChartMetricColors, string][] = [
  ['requests', FALLBACK.metric.requests],
  ['success', FALLBACK.metric.success],
  ['tokens', FALLBACK.metric.tokens],
  ['cost', FALLBACK.metric.cost],
  ['cache', FALLBACK.metric.cache],
  ['hit', FALLBACK.metric.hit],
]

function readVar(style: CSSStyleDeclaration, name: string, fallback: string): string {
  return style.getPropertyValue(name).trim() || fallback
}

/** 从当前 html 主题读取图表 token（切换主题后重新调用） */
export function readChartTheme(): ChartTheme {
  if (typeof window === 'undefined') return FALLBACK
  const style = getComputedStyle(document.documentElement)
  const metric = { ...FALLBACK.metric }
  for (const [key, fallback] of METRIC_FALLBACK) {
    metric[key] = readVar(style, `--nx-chart-metric-${key}`, fallback)
  }
  return {
    palette: FALLBACK.palette.map((fallback, index) =>
      readVar(style, `--nx-chart-${index + 1}`, fallback),
    ),
    axis: readVar(style, '--nx-chart-axis', FALLBACK.axis),
    split: readVar(style, '--nx-chart-split', FALLBACK.split),
    tooltipBg: readVar(style, '--nx-chart-tooltip-bg', FALLBACK.tooltipBg),
    tooltipBorder: readVar(style, '--nx-chart-tooltip-border', FALLBACK.tooltipBorder),
    tooltipText: readVar(style, '--nx-chart-tooltip-text', FALLBACK.tooltipText),
    loadingMask: readVar(style, '--nx-chart-loading-mask', FALLBACK.loadingMask),
    metric,
  }
}
