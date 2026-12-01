import { computed, ref } from 'vue'
import { useBreakpoint } from './useBreakpoint'

export type ListViewMode = 'card' | 'list'
type DefaultViewMode = ListViewMode | 'auto'

const STORAGE_PREFIX = 'nextapi.listView.'

function readStored(scope: string): ListViewMode | null {
  if (typeof window === 'undefined') return null
  try {
    const value = window.localStorage.getItem(STORAGE_PREFIX + scope)
    return value === 'card' || value === 'list' ? value : null
  } catch {
    return null
  }
}

function writeStored(scope: string, mode: ListViewMode) {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(STORAGE_PREFIX + scope, mode)
  } catch {
    // 隐私模式等场景 localStorage 不可写：本次会话仍可切换，只是不持久化
  }
}

/**
 * 列表展示方式：卡片 / 列表。
 *
 * - 默认按断点自动选择（手机卡片、宽屏列表），也允许页面指定默认值；
 * - 用户切换后按 scope 记住，刷新与下次打开保持；
 * - 显式选择优先于断点，因此手机上也能强制列表视图。
 */
export function useListView(scope: string, defaultMode: DefaultViewMode = 'auto') {
  const { isMobile } = useBreakpoint()
  const stored = ref<ListViewMode | null>(readStored(scope))

  const viewMode = computed<ListViewMode>({
    get: () => {
      if (stored.value) return stored.value
      if (defaultMode === 'auto') return isMobile.value ? 'card' : 'list'
      return defaultMode
    },
    set: (next) => {
      stored.value = next
      writeStored(scope, next)
    },
  })

  const isCard = computed(() => viewMode.value === 'card')
  const isList = computed(() => viewMode.value === 'list')

  return { viewMode, isCard, isList }
}