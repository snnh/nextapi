<template>
  <div class="page models-page">
    <!-- 一级页签：四个子页并排直达；窄屏不再经过「列表 → 详情」两步 -->
    <div class="models-nav">
      <nav class="models-tabs" role="tablist" aria-label="模型接入子页">
        <button
          v-for="(it, i) in navItems"
          :id="`models-tab-${it.key}`"
          :key="it.key"
          type="button"
          role="tab"
          class="models-tab"
          :class="{ 'is-active': it.key === activeTab }"
          :aria-selected="it.key === activeTab"
          :aria-controls="visited.has(it.key) ? `models-panel-${it.key}` : undefined"
          :tabindex="it.key === activeTab ? 0 : -1"
          :aria-label="it.badge && it.badgeTitle ? `${it.label}，${it.badgeTitle}` : it.label"
          @click="onNavSelect(it.key)"
          @keydown="onTabKeydown($event, i)"
        >
          <el-icon class="models-tab-icon" aria-hidden="true"><component :is="it.icon" /></el-icon>
          <span class="models-tab-label">
            <span class="label-full">{{ it.label }}</span>
            <span class="label-short" aria-hidden="true">{{ it.short }}</span>
          </span>
          <span v-if="it.badge" class="models-tab-badge" :title="it.badgeTitle">{{ it.badge }}</span>
        </button>
      </nav>
    </div>

    <div class="models-content">
      <!-- 已访问过的子页才挂载（v-show 保留筛选与滚动状态）；四个面板按需异步加载 -->
      <div
        v-if="visited.has('upstreams')"
        v-show="activeTab === 'upstreams'"
        id="models-panel-upstreams"
        role="tabpanel"
        aria-labelledby="models-tab-upstreams"
      >
        <UpstreamsPanel />
      </div>
      <div
        v-if="visited.has('routes')"
        v-show="activeTab === 'routes'"
        id="models-panel-routes"
        role="tabpanel"
        aria-labelledby="models-tab-routes"
      >
        <RoutesPanel />
      </div>
      <div
        v-if="visited.has('aliases')"
        v-show="activeTab === 'aliases'"
        id="models-panel-aliases"
        role="tabpanel"
        aria-labelledby="models-tab-aliases"
      >
        <AliasesPanel />
      </div>
      <div
        v-if="visited.has('pricing')"
        v-show="activeTab === 'pricing'"
        id="models-panel-pricing"
        role="tabpanel"
        aria-labelledby="models-tab-pricing"
      >
        <PricingPanel />
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import {
  computed,
  defineAsyncComponent,
  defineComponent,
  h,
  nextTick,
  onMounted,
  onBeforeUnmount,
  reactive,
  ref,
  watch,
  type Component,
} from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Coin, Connection, Operation, Switch } from '@element-plus/icons-vue'
import SkeletonBlock from '@/components/common/SkeletonBlock.vue'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { useModelBadges } from '@/composables/useModelBadges'
import { usePageHeader } from '@/composables/usePageHeader'
import { pricingApi } from '@/api'
import { MODEL_TAB_COPY } from '@/views/models/modelCopy'

/** 异步面板的首帧占位：轻量骨架，避免切子页时内容区空白闪烁 */
const PanelLoading = defineComponent({
  name: 'PanelLoading',
  setup() {
    return () =>
      h('div', { class: 'panel-loading', role: 'status', 'aria-label': '正在加载内容' }, [
        h(SkeletonBlock, { width: '32%', height: 18 }),
        h(SkeletonBlock, { height: 96, radius: 'var(--nx-radius-lg)' }),
        h(SkeletonBlock, { height: 96, radius: 'var(--nx-radius-lg)' }),
      ])
  },
})

/** 面板按需加载：120ms 内加载完成则不出现占位，避免快网络下闪一下骨架 */
const ASYNC_PANEL_DELAY = 120
const UpstreamsPanel = defineAsyncComponent({
  loader: () => import('@/views/models/UpstreamsPanel.vue'),
  loadingComponent: PanelLoading,
  delay: ASYNC_PANEL_DELAY,
})
const RoutesPanel = defineAsyncComponent({
  loader: () => import('@/views/models/RoutesPanel.vue'),
  loadingComponent: PanelLoading,
  delay: ASYNC_PANEL_DELAY,
})
const AliasesPanel = defineAsyncComponent({
  loader: () => import('@/views/models/AliasesPanel.vue'),
  loadingComponent: PanelLoading,
  delay: ASYNC_PANEL_DELAY,
})
const PricingPanel = defineAsyncComponent({
  loader: () => import('@/views/models/PricingPanel.vue'),
  loadingComponent: PanelLoading,
  delay: ASYNC_PANEL_DELAY,
})

const TAB_KEYS = ['upstreams', 'routes', 'aliases', 'pricing'] as const
type TabKey = (typeof TAB_KEYS)[number]

interface ModelsTabItem {
  key: TabKey
  label: string
  /** 手机窄屏使用的短标签（避免四等分后溢出） */
  short: string
  icon: Component
  badge?: number
  badgeTitle?: string
}

/** 跨子页联动的查询参数：模型 / 上游 / 路由视图 / 计价子页 / 一次性动作 */
const CONTEXT_KEYS = ['model', 'upstream', 'mode', 'sub', 'edit', 'new'] as const

const { routeDirty, unpriced } = useModelBadges()

const navItems = computed<ModelsTabItem[]>(() => [
  { key: 'upstreams', label: '上游供应商', short: '上游', icon: Connection },
  {
    key: 'routes',
    label: '模型路由',
    short: '路由',
    icon: Operation,
    badge: routeDirty.value > 0 ? routeDirty.value : undefined,
    badgeTitle: routeDirty.value > 0 ? `${routeDirty.value} 条路由改动未保存` : undefined,
  },
  { key: 'aliases', label: '模型别名', short: '别名', icon: Switch },
  {
    key: 'pricing',
    label: '价格管理',
    short: '价格',
    icon: Coin,
    badge: unpriced.value > 0 ? unpriced.value : undefined,
    badgeTitle: unpriced.value > 0 ? `${unpriced.value} 个模型未定价` : undefined,
  },
])

const route = useRoute()
const router = useRouter()
const { isMobile } = useBreakpoint()
const { setHeader, clearHeader } = usePageHeader()

function isTabKey(v: string): v is TabKey {
  return (TAB_KEYS as readonly string[]).includes(v)
}

function tabFromQuery(): TabKey {
  const raw = route.query.tab
  const v = typeof raw === 'string' ? raw : ''
  return isTabKey(v) ? v : 'upstreams'
}

// 初始化即按 URL 页签决定首屏面板，避免深链到价格/别名时先挂载上游面板发起多余请求
const initialTab = tabFromQuery()
const activeTab = ref<TabKey>(initialTab)
const visited = reactive(new Set<TabKey>([initialTab]))

/**
 * 切换子页：
 * - cleanContext=true（用户手动点页签）时清掉联动上下文，避免旧模型/上游条件残留到新页；
 * - 外部深链（路由详情、向导、其他面板跳转）保留上下文，由目标面板自行消费。
 */
function switchTab(key: string, cleanContext = false) {
  if (!isTabKey(key)) return
  const changed = activeTab.value !== key
  activeTab.value = key
  visited.add(key)
  if (key === 'pricing') void refreshUnpricedBadge()
  if (changed) nextTick(scrollContentTop)

  if (!cleanContext && route.query.tab === key) return
  const q: Record<string, string> = {}
  if (!cleanContext) {
    for (const [k, v] of Object.entries(route.query)) {
      if (typeof v === 'string' && v !== '') q[k] = v
    }
  } else {
    const hasContext = CONTEXT_KEYS.some((k) => k in route.query)
    if (route.query.tab === key && !hasContext) return
    for (const [k, v] of Object.entries(route.query)) {
      if (
        k !== 'tab' &&
        !(CONTEXT_KEYS as readonly string[]).includes(k) &&
        typeof v === 'string' &&
        v !== ''
      ) {
        q[k] = v
      }
    }
  }
  q.tab = key
  router.replace({ query: q })
}

/** 未定价数徽标：失败静默，不阻塞页面 */
async function refreshUnpricedBadge() {
  try {
    unpriced.value = (await pricingApi.unpriced()).length
  } catch {
    /* 徽标仅为提示，失败忽略 */
  }
}

/** 页面滚动容器是 MainLayout 的 #main（不是 window） */
function scrollContentTop() {
  document.getElementById('main')?.scrollTo({ top: 0, behavior: 'smooth' })
}

/** 手动点页签：清掉联动上下文，避免从别处带来的模型/上游条件继续生效 */
function onNavSelect(key: string) {
  if (key === activeTab.value) return
  switchTab(key, true)
}

/** 页签键盘导航：左右 / Home / End */
function onTabKeydown(e: KeyboardEvent, index: number) {
  const len = navItems.value.length
  let next = -1
  if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (index + 1) % len
  else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = (index - 1 + len) % len
  else if (e.key === 'Home') next = 0
  else if (e.key === 'End') next = len - 1
  if (next < 0) return
  e.preventDefault()
  const key = navItems.value[next].key
  onNavSelect(key)
  nextTick(() => document.getElementById(`models-tab-${key}`)?.focus())
}

const activeLabel = computed(() => navItems.value.find((item) => item.key === activeTab.value)?.label ?? '')

/** 顶栏说明：与各子页原有的页头说明保持一致 */
const TAB_HELP: Record<TabKey, string> = {
  upstreams: MODEL_TAB_COPY.upstreams.pageDesc,
  routes: MODEL_TAB_COPY.routes.pageDesc,
  aliases: MODEL_TAB_COPY.aliases.pageDesc,
  pricing: MODEL_TAB_COPY.pricing.pageDesc,
}

/** 模块名：与路由表 meta.title 同源，用于桌面端面包屑首项 */
const moduleTitle = computed(() => (typeof route.meta.title === 'string' ? route.meta.title : '模型接入'))

watch(
  [isMobile, activeLabel, activeTab],
  () => {
    setHeader({
      title: activeLabel.value,
      // 桌面端：面包屑「模型接入 / 上游供应商」；手机端只用 title 显示当前页名
      breadcrumb: [moduleTitle.value, activeLabel.value],
      // 说明只给手机端（桌面端子页正文里已有 page-desc，避免重复）
      help: isMobile.value ? TAB_HELP[activeTab.value] : undefined,
    })
  },
  { immediate: true },
)

onBeforeUnmount(clearHeader)

// 外部跳转（密钥页 / 上游向导 / 路由详情 / 其他面板联动）会直接改 query.tab：这里反向同步页签
watch(
  () => route.query.tab,
  (raw) => {
    const v = typeof raw === 'string' ? raw : ''
    if (!isTabKey(v) || v === activeTab.value) return
    switchTab(v)
  },
)

onMounted(() => {
  void refreshUnpricedBadge()
  // query 中存在但非法 → 移除，避免污染 URL
  const raw = route.query.tab
  if (typeof raw === 'string' && raw !== activeTab.value) {
    const q = { ...route.query }
    delete q.tab
    router.replace({ query: q })
  }
})
</script>

<style scoped>
/* 一级页签：全宽分段导航，贴在内容区顶部；滚动时吸顶，避免悬浮卡片感 */
.models-nav {
  position: sticky;
  top: 0;
  z-index: 5;
  margin: calc(var(--nx-space-2) * -1) 0 var(--nx-space-2);
  padding: var(--nx-space-2) 0;
  background: var(--nx-canvas);
}
.models-tabs {
  display: flex;
  align-items: center;
  gap: 4px;
  width: 100%;
  padding: 4px;
  border: 1px solid var(--nx-border-subtle);
  border-radius: var(--nx-radius-lg);
  background: var(--nx-inset);
  overflow-x: auto;
  scrollbar-width: none;
}
.models-tabs::-webkit-scrollbar {
  display: none;
}
.models-tab {
  display: inline-flex;
  flex: 1 1 0;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-width: max-content;
  height: 38px;
  padding: 0 16px;
  border: 0;
  border-radius: var(--nx-radius-md);
  background: transparent;
  color: var(--nx-text-2);
  font-family: inherit;
  font-size: var(--nx-font-body);
  font-weight: 500;
  line-height: 1;
  white-space: nowrap;
  cursor: pointer;
  transition: background-color var(--nx-dur-fast) var(--nx-ease),
    color var(--nx-dur-fast) var(--nx-ease),
    box-shadow var(--nx-dur-fast) var(--nx-ease);
}
.models-tab:hover {
  background: var(--nx-hover);
  color: var(--nx-text);
}
.models-tab.is-active {
  background: var(--nx-surface);
  color: var(--nx-accent);
  font-weight: 600;
  box-shadow: var(--nx-shadow-card);
}
.models-tab:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: 1px;
}
.models-tab-icon {
  font-size: 16px;
}
.label-short {
  display: none;
}
.models-tab-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 18px;
  height: 18px;
  padding: 0 5px;
  border-radius: var(--nx-radius-round);
  background: var(--nx-warning-soft);
  color: var(--nx-warning-strong);
  font-size: var(--nx-font-caption);
  font-weight: 600;
  line-height: 1;
  font-variant-numeric: tabular-nums;
}

.models-content {
  min-width: 0;
}

/* 子页统一表面：大圆角（--nx-radius-xl）、无边框、轻阴影；表格与搜索沿用同一套层级 */
.models-page :deep(.section-card) {
  border: 0;
  border-radius: var(--nx-radius-xl);
  box-shadow: var(--nx-shadow-card);
}
.models-page :deep(.section-card > .el-card__header) {
  border-bottom-color: var(--nx-border-subtle);
}
.models-page :deep(.search-input .el-input__wrapper) {
  border-radius: var(--nx-radius-round);
}
/* 卡片列表项比外框收一档圆角，形成嵌套层级 */
.models-page :deep(.up-card),
.models-page :deep(.route-card) {
  border: 0;
  border-radius: var(--nx-radius-lg);
  background: var(--nx-surface);
  box-shadow: var(--nx-shadow-card);
}

@media (max-width: 839px) {
  .models-nav {
    margin-top: 0;
    padding: var(--nx-space-1) 0 var(--nx-space-2);
  }
  .models-tab {
    height: 40px;
    padding: 0 10px;
    gap: 6px;
    font-size: var(--nx-font-small);
  }
  .models-tab-badge {
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
  }
  /* 页名与说明在顶栏，子页正文不再重复两行说明 */
  .models-page :deep(.page-desc) {
    display: none;
  }
}
@media (max-width: 599px) {
  .models-tab {
    padding: 0 6px;
    gap: 4px;
  }
  .models-tab-icon {
    display: none;
  }
  .label-full {
    display: none;
  }
  .label-short {
    display: inline;
  }
}
</style>
