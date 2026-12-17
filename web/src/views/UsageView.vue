<template>
  <div class="page usage-page">
    <!-- 404 兜底：路由把未知路径重定向到 /usage?from=<原地址>，这里给出可关闭的说明 -->
    <el-alert
      v-if="notFoundFrom"
      class="not-found-alert"
      type="warning"
      show-icon
      :title="`原地址 ${notFoundFrom} 不存在，已跳转到用量与日志`"
      @close="dismissNotFoundFrom"
    />

    <!-- 页头：刷新全部（两段唯一的联动入口）；页面说明统一放在顶栏 HelpTip，避免与正文重复 -->
    <div class="page-head">
      <div class="page-head-actions usage-head-actions">
        <span class="hint refresh-status">{{ autoRefreshHint }}</span>
        <el-button :icon="Refresh" :loading="refreshing" @click="refreshAll">刷新全部</el-button>
      </div>
    </div>

    <!-- 全局筛选：两段共用，避免同一页面出现两套相同条件 -->
    <UsageFilterBar />

    <!-- ① 用量统计 -->
    <div id="usage-overview" class="usage-section">
      <OverviewSection ref="overviewRef" @drill-logs="scrollToLogs" />
    </div>

    <!-- ② 请求日志：进入视口前 200px 才挂载，避免首屏并发全部请求 -->
    <p class="sr-only" aria-live="polite" role="status">{{ drillAnnouncement }}</p>
    <div id="usage-logs" ref="logsAnchor" class="usage-section">
      <LogsSection v-if="logsReady" ref="logsRef" />
      <div v-else class="lazy-block">
        <span class="hint">请求日志 · 滚动到此处自动加载</span>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { scrollBehavior } from '@/utils/scroll'
import { computed, nextTick, onBeforeUnmount, onMounted, onUnmounted, ref } from 'vue'
import { Refresh } from '@element-plus/icons-vue'
import OverviewSection from '@/views/usage/OverviewSection.vue'
import LogsSection from '@/views/usage/LogsSection.vue'
import UsageFilterBar from '@/views/usage/UsageFilterBar.vue'
import { useLazySection } from '@/composables/useLazySection'
import { usePageHeader } from '@/composables/usePageHeader'
import { useRoute, useRouter } from 'vue-router'
import { useUsageFilters } from '@/composables/useUsageFilters'

const overviewRef = ref<InstanceType<typeof OverviewSection> | null>(null)
const logsRef = ref<InstanceType<typeof LogsSection> | null>(null)
const logsAnchor = ref<HTMLElement | null>(null)
const { ready: logsReady, forceReady: forceLogsReady } = useLazySection(logsAnchor)
const route = useRoute()
const router = useRouter()
const { rangePreset, model, refreshRollingRange, syncFromRouteOnEnter } = useUsageFilters()
// 进入页面先按 URL 恢复共享条件；无 query 时回落默认，避免沿用上次离开时的筛选
syncFromRouteOnEnter()

const refreshing = ref(false)
/** 钻取 / 深链定位日志段时的读屏播报 */
const drillAnnouncement = ref('')
/**
 * 自动刷新语义的唯一文案出口（页头一行）：明确只作用于「今日」滚动区间，
 * 其它预设只有手动刷新会把结束时间推进到当前。筛选条/日志段不再重复这句话。
 */
const autoRefreshHint = computed(() => {
  if (rangePreset.value === 'today') return '今日范围每 60 秒自动更新'
  if (['7d', '30d', '90d', '1y'].includes(rangePreset.value)) {
    return '刷新会把区间推进到当前时间'
  }
  return '修改筛选后自动生效'
})

// —— 404 兜底提示（路由把未知路径重定向到 /usage?from=<原地址>）——
/** 已被用户关闭的来源地址（同一地址不再重复提示） */
const dismissedFrom = ref('')
/** 触发提示的来源地址原文；无 from 或已关闭时为空 */
const notFoundFromRaw = computed(() => {
  const v = route.query.from
  const raw = (Array.isArray(v) ? v[0] : v) ?? ''
  const s = String(raw).trim()
  return s && s !== dismissedFrom.value ? s : ''
})
/** 展示用（过长地址截断，完整地址在 title 里） */
const notFoundFrom = computed(() => {
  const s = notFoundFromRaw.value
  return s.length > 80 ? `${s.slice(0, 80)}…` : s
})

/** 关闭提示：先从本地隐藏，再把 from 从 URL 去掉（保留筛选参数，不触发重载） */
function dismissNotFoundFrom() {
  dismissedFrom.value = notFoundFromRaw.value
  if (!('from' in route.query)) return
  const q: Record<string, string> = {}
  for (const [k, v] of Object.entries(route.query)) {
    if (k === 'from') continue
    const val = Array.isArray(v) ? v[0] : v
    if (typeof val === 'string' && val !== '') q[k] = val
  }
  void router.replace({ path: route.path, query: q, hash: route.hash })
}
/** 今日视图的滚动刷新间隔；只在页面可见且预设为 today 时执行。 */
const AUTO_REFRESH_MS = 60_000
let autoRefreshTimer: number | undefined

const USAGE_HELP = '按时间范围查看请求量、Token、成本与延迟；页面底部可直接排查具体请求。'
const { setHeader, clearHeader } = usePageHeader()
setHeader({ help: USAGE_HELP })
onBeforeUnmount(clearHeader)

onMounted(async () => {
  // 深链/状态徽标直达日志段：跳过懒加载等待，挂载后滚到目标。
  if (route.hash === '#usage-logs') {
    forceLogsReady()
    await nextTick()
    document.getElementById('usage-logs')?.scrollIntoView({ block: 'start' })
    focusLogsHeading()
    drillAnnouncement.value = '已定位到请求日志'
  }
  // 「今日」是滚动区间：页面可见时每分钟推进结束时间并触发两段重载。
  // 7d/30d/90d/1y 不自动刷新，避免宽区间统计频繁扫描；手动刷新仍会推进区间。
  autoRefreshTimer = window.setInterval(() => {
    if (document.visibilityState === 'visible' && rangePreset.value === 'today') {
      refreshRollingRange()
    }
  }, AUTO_REFRESH_MS)
  document.addEventListener('visibilitychange', onVisibilityChange)
})

function onVisibilityChange() {
  // 从后台切回时立即补一次；隐藏期间不发请求。
  if (document.visibilityState === 'visible' && rangePreset.value === 'today') {
    refreshRollingRange()
  }
}

onUnmounted(() => {
  if (autoRefreshTimer) window.clearInterval(autoRefreshTimer)
  document.removeEventListener('visibilitychange', onVisibilityChange)
})

/** 把焦点移到日志段标题，读屏用户能确认已切换区域（不抢滚动位置） */
function focusLogsHeading() {
  document.querySelector<HTMLElement>('#usage-logs .section-title')?.focus({ preventScroll: true })
}

/** 排行钻取：条件已由共享筛选带入，这里只负责展开日志段、滚过去并播报 */
async function scrollToLogs() {
  forceLogsReady()
  await nextTick()
  document.getElementById('usage-logs')?.scrollIntoView({ behavior: scrollBehavior(), block: 'start' })
  focusLogsHeading()
  drillAnnouncement.value = model.value
    ? `已按模型「${model.value}」筛选并定位到请求日志`
    : '已定位到请求日志'
}

/** 刷新全部：展开日志段并同时重载两段数据（无需二次确认） */
async function refreshAll() {
  refreshing.value = true
  // 手动刷新也要把「今日/近 N 天」的结束时间推进到当前，避免一直停在切换预设的时刻。
  refreshRollingRange(false)
  forceLogsReady()
  await nextTick()
  try {
    await Promise.all([overviewRef.value?.refresh(), logsRef.value?.refresh()])
  } finally {
    refreshing.value = false
  }
}
</script>

<style scoped>
/* 移动端：页头与段头只保留必要信息，把首屏还给筛选与数据 */
@media (max-width: 839px) {
  /* 顶栏已给出页面名与页面说明；手机保留页头一行（自动刷新说明 + 刷新全部） */
  .usage-page :deep(.page-head) {
    margin-bottom: var(--nx-space-2);
  }
  .usage-page :deep(.usage-head-actions) {
    width: 100%;
    justify-content: space-between;
    flex-wrap: nowrap;
  }
  .usage-page :deep(.refresh-status) {
    font-size: var(--nx-font-caption);
  }
  /* 段头改成一行：标题 + 图标按钮（按钮已在移动端去文字） */
  .usage-page :deep(.section-head) {
    flex-direction: row;
    align-items: center;
    flex-wrap: nowrap;
    margin-bottom: var(--nx-space-3);
  }
  .usage-page :deep(.section-head-main) {
    width: auto;
    min-width: 0;
  }
  .usage-page :deep(.section-head-actions) {
    width: auto;
    flex: none;
    margin-left: auto;
    flex-wrap: nowrap;
  }
  .usage-page :deep(.section-head .hint) {
    display: none;
  }
  /* 卡片内边距收紧：手机宽度下 16px 内边距过于奢侈；筛选卡使用自己的紧凑内边距 */
  .usage-page :deep(.el-card:not(.filter-card) .el-card__body) {
    padding: var(--nx-space-4);
  }
  .usage-page :deep(.filter-card) {
    margin-bottom: var(--nx-space-3);
  }
}

@media (max-width: 599px) {
  .usage-page {
    padding-top: var(--nx-space-2);
  }
}

.usage-page {
  --usage-section-gap: var(--nx-space-6);
}

/* 404 兜底提示：贴在页头之上，不参与页头对齐 */
.not-found-alert {
  margin-bottom: var(--nx-space-4);
}

/* 页头只剩操作区：保持右对齐，与其它页面的页头布局一致 */
.usage-page .usage-head-actions {
  margin-left: auto;
}

.usage-section + .usage-section {
  margin-top: var(--usage-section-gap);
  padding-top: var(--nx-space-5);
  border-top: 1px solid var(--nx-border-subtle);
}

@media (max-width: 839px) {
  .usage-section + .usage-section {
    margin-top: var(--nx-space-4);
    padding-top: var(--nx-space-4);
  }
}

.lazy-block {
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 200px;
  border: 1px dashed var(--nx-border);
  border-radius: var(--nx-radius-md);
  background: var(--nx-subtle);
}
.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}
</style>