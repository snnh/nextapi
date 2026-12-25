<template>
  <div class="page models-page">
    <!-- 一级页签：四个子页并排直达；窄屏不再经过「列表 → 详情」两步 -->
    <div class="models-nav">
      <PageTabs
        :items="navItems"
        :model-value="activeTab"
        id-prefix="models"
        aria-label="模型接入子页"
        @update:model-value="onNavSelect"
      />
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
import { scrollBehavior } from '@/utils/scroll'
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
import PageTabs from '@/components/common/PageTabs.vue'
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
  controls?: string
}

/** 跨子页联动的查询参数：模型 / 上游 / 路由视图 / 计价子页 / 一次性动作 */
const CONTEXT_KEYS = ['model', 'upstream', 'mode', 'sub', 'edit', 'new'] as const

const { routeDirty, unpriced } = useModelBadges()

const navItems = computed<ModelsTabItem[]>(() => {
  const panelOf = (key: TabKey) => (visited.has(key) ? `models-panel-${key}` : undefined)
  return [
    { key: 'upstreams', label: '上游供应商', short: '上游', icon: Connection, controls: panelOf('upstreams') },
    {
      key: 'routes',
      label: '模型路由',
      short: '路由',
      icon: Operation,
      controls: panelOf('routes'),
      badge: routeDirty.value > 0 ? routeDirty.value : undefined,
      badgeTitle: routeDirty.value > 0 ? `${routeDirty.value} 条路由改动未保存` : undefined,
    },
    { key: 'aliases', label: '模型别名', short: '别名', icon: Switch, controls: panelOf('aliases') },
    {
      key: 'pricing',
      label: '价格管理',
      short: '价格',
      icon: Coin,
      controls: panelOf('pricing'),
      badge: unpriced.value > 0 ? unpriced.value : undefined,
      badgeTitle: unpriced.value > 0 ? `${unpriced.value} 个模型未定价` : undefined,
    },
  ]
})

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
  document.getElementById('main')?.scrollTo({ top: 0, behavior: scrollBehavior() })
}

/** 手动点页签：清掉联动上下文，避免从别处带来的模型/上游条件继续生效（重复点当前页签也清理） */
function onNavSelect(key: string) {
  switchTab(key, true)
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
      // 页面说明统一由顶栏 HelpTip 提供，各断点一致
      help: TAB_HELP[activeTab.value],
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
.models-page {
  /* 吸顶页签实际高度：桌面 64 / 平板 62 / 手机 50；计价预览卡等 sticky 元素据此避让 */
  --nx-models-nav-h: 64px;
}

.models-nav {
  position: sticky;
  top: 0;
  z-index: 5;
  /* 吸顶条铺满内容区：负边距抵消 .page 左右 padding，避免内容从两侧缝隙穿过 */
  margin: calc(var(--nx-space-2) * -1) calc(var(--nx-page-pad) * -1) var(--nx-space-2);
  padding: var(--nx-space-2) var(--nx-page-pad);
  background: var(--nx-canvas);
}

.models-content {
  min-width: 0;
}

/* 页面说明统一在顶栏 HelpTip；子页正文不再重复说明行 */
.models-page :deep(.page-desc) {
  display: none;
}
/* 说明隐藏后页头只剩操作区，保持右对齐 */
.models-page :deep(.page-head-actions) {
  margin-left: auto;
}
/* 仅含说明的页头（价格管理）随说明一起隐藏，避免留下空白行 */
.models-page :deep(.pricing-page-head) {
  display: none;
}

@media (max-width: 839px) {
  .models-page {
    --nx-models-nav-h: 62px;
  }
  .models-nav {
    margin-top: 0;
    padding: var(--nx-space-1) var(--nx-page-pad) var(--nx-space-2);
  }
  .models-page :deep(.page-head) {
    margin-bottom: var(--nx-space-3);
  }
}

@media (max-width: 599px) {
  /* 手机：顶部导航/操作行收紧，操作按钮占满可用宽度，避免上半区过空 */
  .models-page {
    --nx-models-nav-h: 50px;
    padding-top: var(--nx-space-2);
  }
  .models-page .models-nav {
    margin: 0 calc(var(--nx-page-pad) * -1) var(--nx-space-2);
    padding: 0 var(--nx-page-pad);
  }
  .models-page :deep(.page-head) {
    margin-bottom: var(--nx-space-2);
  }
  .models-page :deep(.page-head-actions) {
    width: 100%;
  }
  .models-page :deep(.page-head-actions > .el-dropdown) {
    flex: 1 1 auto;
  }
  .models-page :deep(.page-head-actions > .el-dropdown .el-button) {
    width: 100%;
  }
  .models-page :deep(.page-head-actions > .el-button:only-child) {
    width: 100%;
  }
}
</style>
