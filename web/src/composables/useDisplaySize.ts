import { computed, readonly, ref } from 'vue'

export type DisplaySize = 'small' | 'standard' | 'large' | 'xlarge'

const STORAGE_KEY = 'nextapi.displaySize'
const DEFAULT_DISPLAY_SIZE: DisplaySize = 'standard'

export interface DisplaySizeOption {
  value: DisplaySize
  label: string
  hint: string
  /** 字号缩放倍率；0.9 = 90% */
  scale: number
}

export const DISPLAY_SIZE_OPTIONS: readonly DisplaySizeOption[] = [
  { value: 'small', label: '小', hint: '90%', scale: 0.9 },
  { value: 'standard', label: '标准', hint: '100%', scale: 1 },
  { value: 'large', label: '大', hint: '110%', scale: 1.1 },
  { value: 'xlarge', label: '特大', hint: '120%', scale: 1.2 },
]

const displaySize = ref<DisplaySize>(DEFAULT_DISPLAY_SIZE)
let initialized = false

function isDisplaySize(v: unknown): v is DisplaySize {
  return DISPLAY_SIZE_OPTIONS.some((o) => o.value === v)
}

function readStored(): DisplaySize {
  try {
    const value = localStorage.getItem(STORAGE_KEY)
    if (isDisplaySize(value)) return value
  } catch {
    /* 隐私模式下 localStorage 不可用 */
  }
  return DEFAULT_DISPLAY_SIZE
}

function applyDisplaySize(next: DisplaySize) {
  const root = document.documentElement
  // standard 不写属性：直接回落到 :root 的 --nx-font-scale: 1
  if (next === DEFAULT_DISPLAY_SIZE) delete root.dataset.displaySize
  else root.dataset.displaySize = next
}

/** 幂等初始化：index.html 已在首屏前写入/移除 data-display-size，这里只同步内存状态 */
export function initDisplaySize() {
  if (initialized) return
  initialized = true
  displaySize.value = readStored()
  applyDisplaySize(displaySize.value)
}

export function setDisplaySize(next: DisplaySize) {
  if (!isDisplaySize(next)) return
  displaySize.value = next
  applyDisplaySize(next)
  try {
    localStorage.setItem(STORAGE_KEY, next)
  } catch {
    /* 存储失败不影响当前会话 */
  }
}

export function useDisplaySize() {
  initDisplaySize()
  return {
    displaySize: readonly(displaySize),
    currentLabel: computed(
      () => DISPLAY_SIZE_OPTIONS.find((o) => o.value === displaySize.value)?.label ?? '标准',
    ),
    setDisplaySize,
  }
}
