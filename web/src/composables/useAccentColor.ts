import { computed, readonly, ref } from 'vue'

export type AccentColor = 'green' | 'blue' | 'violet' | 'amber' | 'rose' | 'teal'

const STORAGE_KEY = 'nextapi.accent'
const DEFAULT_ACCENT: AccentColor = 'green'

export interface AccentOption {
  value: AccentColor
  label: string
  hint: string
}

export const ACCENT_OPTIONS: readonly AccentOption[] = [
  { value: 'green', label: '品牌绿', hint: '默认' },
  { value: 'blue', label: '海蓝', hint: '冷静' },
  { value: 'violet', label: '靛紫', hint: '沉稳' },
  { value: 'amber', label: '琥珀', hint: '温暖' },
  { value: 'rose', label: '玫红', hint: '明快' },
  { value: 'teal', label: '青碧', hint: '清爽' },
]

const accent = ref<AccentColor>(DEFAULT_ACCENT)
let initialized = false

function isAccent(v: unknown): v is AccentColor {
  return ACCENT_OPTIONS.some((o) => o.value === v)
}

function readStored(): AccentColor {
  try {
    const value = localStorage.getItem(STORAGE_KEY)
    if (isAccent(value)) return value
  } catch {
    /* 隐私模式下 localStorage 不可用 */
  }
  return DEFAULT_ACCENT
}

function applyAccent(next: AccentColor) {
  const root = document.documentElement
  // green 不写属性：直接回落到 theme.css 的默认品牌绿（与密度默认口径一致）
  if (next === DEFAULT_ACCENT) delete root.dataset.accent
  else root.dataset.accent = next
}

/** 幂等初始化：index.html 已在首屏前写入/移除 data-accent，这里只同步内存状态 */
export function initAccentColor() {
  if (initialized) return
  initialized = true
  accent.value = readStored()
  applyAccent(accent.value)
}

export function setAccentColor(next: AccentColor) {
  if (!isAccent(next)) return
  accent.value = next
  applyAccent(next)
  try {
    localStorage.setItem(STORAGE_KEY, next)
  } catch {
    /* 存储失败不影响当前会话 */
  }
}

export function useAccentColor() {
  initAccentColor()
  return {
    accent: readonly(accent),
    currentLabel: computed(
      () => ACCENT_OPTIONS.find((o) => o.value === accent.value)?.label ?? '品牌绿',
    ),
    setAccentColor,
  }
}
