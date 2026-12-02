<template>
  <div class="page models-page">
    <div class="models-layout">
      <SectionNav
        v-model:list-open="navListOpen"
        :items="navItems"
        :active="activeTab"
        @select="onNavSelect"
      />

      <div v-if="isWide || !navListOpen" class="models-content">
        <!-- 已访问过的子页才挂载（v-show 保留筛选与滚动状态） -->
        <div v-if="visited.has('upstreams')" v-show="activeTab === 'upstreams'">
          <UpstreamsPanel />
        </div>
        <div v-if="visited.has('routes')" v-show="activeTab === 'routes'">
          <RoutesPanel />
        </div>
        <div v-if="visited.has('aliases')" v-show="activeTab === 'aliases'">
          <AliasesPanel />
        </div>
        <div v-if="visited.has('pricing')" v-show="activeTab === 'pricing'">
          <PricingPanel />
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Coin, Connection, Operation, Switch } from '@element-plus/icons-vue'
import SectionNav, { type SectionNavItem } from '@/components/common/SectionNav.vue'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { useModelBadges } from '@/composables/useModelBadges'
import { usePageHeader } from '@/composables/usePageHeader'
import { pricingApi } from '@/api'
import UpstreamsPanel from '@/views/models/UpstreamsPanel.vue'
import { MODEL_TAB_COPY } from '@/views/models/modelCopy'
import RoutesPanel from '@/views/models/RoutesPanel.vue'
import AliasesPanel from '@/views/models/AliasesPanel.vue'
import PricingPanel from '@/views/models/PricingPanel.vue'

const TAB_KEYS = ['upstreams', 'routes', 'aliases', 'pricing'] as const
type TabKey = (typeof TAB_KEYS)[number]

const { routeDirty, unpriced } = useModelBadges()

const navItems = computed<SectionNavItem[]>(() => [
  { key: 'upstreams', label: '上游供应商', icon: Connection, desc: MODEL_TAB_COPY.upstreams.navDesc },
  {
    key: 'routes',
    label: '模型路由',
    icon: Operation,
    desc: MODEL_TAB_COPY.routes.navDesc,
    badge: routeDirty.value > 0 ? routeDirty.value : undefined,
    badgeTitle: routeDirty.value > 0 ? `${routeDirty.value} 条路由改动未保存` : undefined,
  },
  { key: 'aliases', label: '模型别名', icon: Switch, desc: MODEL_TAB_COPY.aliases.navDesc },
  {
    key: 'pricing',
    label: '价格管理',
    icon: Coin,
    desc: MODEL_TAB_COPY.pricing.navDesc,
    badge: unpriced.value > 0 ? unpriced.value : undefined,
    badgeTitle: unpriced.value > 0 ? `${unpriced.value} 个模型未定价` : undefined,
  },
])

const route = useRoute()
const router = useRouter()

const activeTab = ref<TabKey>('upstreams')
const visited = reactive(new Set<TabKey>(['upstreams']))
/** 窄屏：是否停在子页列表（false 时显示当前子页） */
const navListOpen = ref(true)
const { isWide, isMobile } = useBreakpoint()
const { setHeader, clearHeader } = usePageHeader()

function tabFromQuery(): TabKey {
  const raw = route.query.tab
  const v = typeof raw === 'string' ? raw : ''
  return (TAB_KEYS as readonly string[]).includes(v) ? (v as TabKey) : 'upstreams'
}

function switchTab(key: string) {
  if (!(TAB_KEYS as readonly string[]).includes(key)) return
  activeTab.value = key as TabKey
  visited.add(key as TabKey)
  if (key === 'pricing') void refreshUnpricedBadge()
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

/** 窄屏点子页卡片：切成功后收起列表，回到内容顶部 */
function onNavSelect(key: string) {
  switchTab(key)
  navListOpen.value = false
  nextTick(scrollContentTop)
}

const activeLabel = computed(() => navItems.value.find((item) => item.key === activeTab.value)?.label ?? '')

/** 顶栏说明：与各子页原有的页头说明保持一致 */
const TAB_HELP: Record<TabKey, string> = {
  upstreams: MODEL_TAB_COPY.upstreams.pageDesc,
  routes: MODEL_TAB_COPY.routes.pageDesc,
  aliases: MODEL_TAB_COPY.aliases.pageDesc,
  pricing: MODEL_TAB_COPY.pricing.pageDesc,
}

/** 窄屏详情态：顶栏显示返回，点击回到子页列表 */
function backToNavList() {
  navListOpen.value = true
  nextTick(scrollContentTop)
}

watch(
  [isMobile, navListOpen, activeLabel],
  () => {
    if (isMobile.value && !navListOpen.value) {
      setHeader({
        title: activeLabel.value,
        help: TAB_HELP[activeTab.value],
        back: { label: '返回模型接入', action: backToNavList },
      })
    } else {
      clearHeader()
    }
  },
  { immediate: true },
)

onUnmounted(clearHeader)

// 页签同步到 URL（刷新 / 深链 / 分享保持）
watch(activeTab, (v) => {
  if (route.query.tab === v) return
  router.replace({ query: { ...route.query, tab: v } })
})

// 外部跳转（密钥页 / 上游向导 / 路由详情）会直接改 query.tab：这里反向同步页签
watch(
  () => route.query.tab,
  (raw) => {
    const v = typeof raw === 'string' ? raw : ''
    if (!(TAB_KEYS as readonly string[]).includes(v) || v === activeTab.value) return
    switchTab(v)
    navListOpen.value = false
    scrollContentTop()
  },
)

onMounted(() => {
  void refreshUnpricedBadge()
  const initial = tabFromQuery()
  activeTab.value = initial
  visited.add(initial)
  // query 中存在但非法 → 移除，避免污染 URL
  const raw = route.query.tab
  if (typeof raw === 'string' && raw !== initial) {
    const q = { ...route.query }
    delete q.tab
    router.replace({ query: q })
  }
  // 窄屏从深链（合法 tab）进入时，直接展示内容而不是分类列表
  if (!isWide.value && raw === initial) navListOpen.value = false
})
</script>

<style scoped>
.models-layout {
  display: grid;
  grid-template-columns: 232px minmax(0, 1fr);
  gap: var(--nx-space-5);
  align-items: start;
}

.models-content {
  min-width: 0;
}

/* 子页统一表面：大圆角、无边框、轻阴影；表格与搜索沿用同一套层级 */
.models-page :deep(.section-card) {
  border: 0;
  border-radius: 24px;
  box-shadow: var(--nx-shadow-card);
}
.models-page :deep(.section-card > .el-card__header) {
  border-bottom-color: var(--nx-border-subtle);
}
.models-page :deep(.search-input .el-input__wrapper) {
  border-radius: var(--nx-radius-round);
}
.models-page :deep(.up-card),
.models-page :deep(.route-card) {
  border: 0;
  border-radius: 18px;
  background: var(--nx-surface);
  box-shadow: var(--nx-shadow-card);
}

@media (max-width: 1099px) {
  .models-layout {
    grid-template-columns: 1fr;
  }
}

/* 手机详情态：返回按钮已移到顶栏，正文不再保留整条返回卡 */
@media (max-width: 839px) {
  .models-page :deep(.detail-back) {
    display: none;
  }
  /* 页名与说明在顶栏，子页正文不再重复两行说明 */
  .models-page :deep(.page-desc) {
    display: none;
  }
}
</style>
