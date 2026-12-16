import { ref, watch } from 'vue'

export interface PersistedColumnsOptions<T extends string> {
  storageKey: string
  valid: readonly T[]
  defaultKeys: () => T[]
  /** true 时即使仍处于默认状态也写入本地（仅用于无「跟随断点自动列」语义的页面） */
  alwaysPersist?: boolean
  /** 至少保留一列；取消勾选最后一列时自动回填该列 */
  minimumOne?: T
}

/**
 * 本地持久化的列显隐状态：
 * - 读取时过滤脏数据/已删除列，localStorage 不可用（隐私模式）自动回落默认；
 * - 支持「自动跟随默认」与用户自定义两种模式（reset 恢复自动）；
 * - 仅在值变化时同步写入，不依赖深监听。
 */
export function usePersistedColumns<T extends string>(options: PersistedColumnsOptions<T>) {
  const validSet = new Set<string>(options.valid)

  function readStored(): T[] | null {
    try {
      const raw = localStorage.getItem(options.storageKey)
      if (!raw) return null
      const arr: unknown = JSON.parse(raw)
      if (!Array.isArray(arr)) return null
      const filtered = arr.filter((k): k is T => typeof k === 'string' && validSet.has(k))
      return filtered.length ? filtered : null
    } catch {
      return null
    }
  }

  const initial = readStored()
  const auto = ref(!options.alwaysPersist && initial === null)
  const columns = ref<T[]>(initial ?? options.defaultKeys())
  let suppress = false

  function markCustom() {
    auto.value = false
  }

  function reset() {
    suppress = true
    auto.value = !options.alwaysPersist
    columns.value = options.defaultKeys()
    try {
      localStorage.removeItem(options.storageKey)
    } catch {
      /* 隐私模式忽略 */
    }
    suppress = false
  }

  watch(
    columns,
    (v) => {
      if (suppress) return
      if (options.minimumOne && v.length === 0) {
        columns.value = [options.minimumOne]
        return
      }
      if (auto.value && !options.alwaysPersist) return
      try {
        localStorage.setItem(options.storageKey, JSON.stringify(v))
      } catch {
        /* 隐私模式忽略 */
      }
    },
    { flush: 'sync' },
  )

  return { columns, auto, markCustom, reset }
}
