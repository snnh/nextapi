// 用量页下拉选项（密钥 / 上游）的共享缓存：
// 页面顶部筛选条与统计段的名称映射复用同一份数据，避免两处各拉一次接口。
import { ref } from 'vue'
import { keyApi, upstreamApi } from '@/api'
import type { ApiKeyRow, UpstreamOut } from '@/api/types'

const keys = ref<ApiKeyRow[]>([])
const upstreams = ref<UpstreamOut[]>([])
let loaded = false
let inflight: Promise<void> | null = null

export function useUsageOptions() {
  /** 幂等加载：并发调用共享同一个请求；失败后允许重试 */
  function ensureLoaded(): Promise<void> {
    if (loaded) return Promise.resolve()
    if (inflight) return inflight
    inflight = Promise.all([keyApi.list(), upstreamApi.list()])
      .then(([k, u]) => {
        keys.value = k
        upstreams.value = u
        loaded = true
      })
      .finally(() => {
        inflight = null
      })
    return inflight
  }

  return { keys, upstreams, ensureLoaded }
}