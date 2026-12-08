// 用量页下拉选项（密钥 / 上游）的共享缓存：
// 页面顶部筛选条与统计段的名称映射复用同一份数据，避免两处各拉一次接口。
import { ref } from 'vue'
import { keyApi, upstreamApi } from '@/api'
import type { ApiKeyRow, UpstreamOut } from '@/api/types'

const keys = ref<ApiKeyRow[]>([])
const upstreams = ref<UpstreamOut[]>([])
let loaded = false
let inflight: Promise<void> | null = null
let inflightGeneration = -1
/** 失效代际：Key/上游写操作后丢弃仍在途的旧响应。 */
let generation = 0

/** Key/上游增删改后调用：下次 ensureLoaded 重新拉取，同时保留旧选项避免闪空。 */
export function invalidateUsageOptions() {
  loaded = false
  generation += 1
}

export function useUsageOptions() {
  /** 幂等加载：并发调用共享同一个请求；失败后允许重试 */
  function ensureLoaded(): Promise<void> {
    if (loaded) return Promise.resolve()
    if (inflight && inflightGeneration === generation) return inflight
    const my = generation
    const request = Promise.all([keyApi.list(), upstreamApi.list()])
      .then(([k, u]) => {
        if (my !== generation) return
        keys.value = k
        upstreams.value = u
        loaded = true
      })
      .finally(() => {
        if (inflight === request) inflight = null
      })
    inflight = request
    inflightGeneration = my
    return request
  }

  return { keys, upstreams, ensureLoaded }
}
