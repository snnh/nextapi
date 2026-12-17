<template>
  <div class="page set-page">
    <!-- 宽屏：页级说明与刷新；手机/平板把刷新放进首页工具条/详情头部 -->
    <div v-if="isWide" class="page-head">
      <div class="page-head-copy">
        <div v-if="settings.length" class="page-head-summary" aria-label="设置项概览">
          <span><b>{{ settings.length }}</b> 项可配置</span>
          <span>热生效 <b>{{ hotCount }}</b></span>
          <span>需重启 <b>{{ restartCount }}</b></span>
          <span>环境锁定 <b>{{ envCount }}</b></span>
        </div>
      </div>
      <div v-if="activeTab !== 'appearance'" class="page-head-actions">
        <el-button :icon="Refresh" :loading="settingsLoading" @click="refreshSettings">刷新设置</el-button>
      </div>
    </div>

    <!-- 初始加载失败：列表页和详情页都要能看到 -->
    <el-alert v-if="loadError" class="load-error" type="error" show-icon :closable="false">
      <div class="load-error-body">
        <span class="err-text">设置加载失败：{{ loadError }}</span>
        <el-button size="small" type="primary" plain :loading="settingsLoading" @click="loadSettings">
          重试
        </el-button>
      </div>
    </el-alert>

    <!-- 首次进入且尚无数据：只在内容区放骨架，不用整页蒙层挡住页面（后续刷新由按钮自身 loading 表达） -->
    <div v-if="firstLoading" class="settings-skeleton" role="status" aria-label="正在加载设置">
      <SkeletonBlock :width="220" :height="18" />
      <SkeletonBlock :height="120" radius="var(--nx-radius-lg)" />
      <SkeletonBlock :height="120" radius="var(--nx-radius-lg)" />
    </div>

    <!-- 手机/平板：设置首页（分组列表） -->
    <div v-if="!firstLoading && showHome" class="settings-home">
      <div class="settings-home-tools">
        <el-input
          v-model="keyword"
          class="settings-search"
          clearable
          :prefix-icon="Search"
          placeholder="搜索设置"
          aria-label="搜索设置"
        />
        <el-button
          class="settings-refresh"
          :icon="Refresh"
          :loading="settingsLoading"
          circle
          title="刷新设置"
          aria-label="刷新设置"
          @click="refreshSettings"
        />
      </div>

      <div v-if="settings.length" class="settings-summary" aria-label="设置项概览">
        <span><b>{{ settings.length }}</b> 项可配置</span>
        <span>热生效 <b>{{ hotCount }}</b></span>
        <span v-if="restartCount">需重启 <b>{{ restartCount }}</b></span>
        <span v-if="envCount">环境锁定 <b>{{ envCount }}</b></span>
      </div>

      <SettingsNav
        v-if="filteredNavItems.length"
        :items="filteredNavItems"
        active=""
        @select="onNavSelect"
      />
      <EmptyState
        v-else
        title="没有匹配的设置"
        description="换个关键词，或清空搜索查看全部分类。"
        :icon="Search"
      >
        <template #actions>
          <el-button @click="keyword = ''">清空搜索</el-button>
        </template>
      </EmptyState>

      <p class="settings-home-hint">
        运行参数保存后立即生效；外观修改实时生效；标注「下次启动」的项需重启服务。
      </p>
    </div>

    <!-- 宽屏双栏 / 窄屏详情；v-if 控制首次挂载，v-show 保留返回列表后的未保存状态 -->
    <div
      v-if="!firstLoading && contentMounted"
      v-show="showContent"
      class="settings-layout"
      :class="{ 'is-wide': isWide }"
    >
      <div v-if="isWide" class="settings-side">
        <el-input
          v-model="keyword"
          class="settings-side-search"
          clearable
          :prefix-icon="Search"
          placeholder="搜索设置分类"
          aria-label="搜索设置分类"
        />
        <SettingsNav
          v-if="filteredNavItems.length"
          :items="filteredNavItems"
          :active="activeTab"
          @select="onNavSelect"
        />
        <EmptyState
          v-else
          title="没有匹配的设置"
          description="换个关键词，或清空搜索查看全部分类。"
          :icon="Search"
        />
      </div>

      <div class="settings-content">
        <div class="settings-detail-head" :class="{ 'is-wide': isWide }">
          <!-- 手机：返回在顶栏；这里只在运行参数有未保存修改时提示。平板保留返回 + 刷新 -->
          <div
            v-if="!isWide && !(isMobile && activeTab === 'appearance')"
            class="settings-detail-bar"
            :class="{ 'is-mobile': isMobile }"
          >
            <el-button v-if="!isMobile" class="settings-back" link :icon="ArrowLeft" @click="goHome">
              全部设置
            </el-button>
            <el-tag
              v-if="isMobile && activeTab === 'runtime' && runtimeDirty > 0"
              class="settings-dirty"
              size="small"
              type="warning"
              effect="plain"
            >
              未保存 {{ runtimeDirty }}
            </el-tag>
            <el-button
              v-if="activeTab !== 'appearance'"
              :icon="Refresh"
              :loading="settingsLoading"
              :circle="!isMobile"
              title="刷新设置"
              aria-label="刷新设置"
              @click="refreshSettings"
            >
              <span v-if="isMobile">刷新设置</span>
            </el-button>
          </div>

          <div v-if="!isMobile" class="settings-detail-title">
            <span class="settings-detail-icon">
              <el-icon><component :is="currentTab.icon" /></el-icon>
            </span>
            <div class="settings-detail-copy">
              <h2>{{ currentTab.label }}</h2>
              <p>{{ currentTab.summary }}</p>
            </div>
            <el-tag
              v-if="activeTab === 'runtime' && runtimeDirty > 0"
              class="settings-dirty"
              size="small"
              type="warning"
              effect="plain"
            >
              未保存 {{ runtimeDirty }}
            </el-tag>
          </div>
        </div>

        <div v-if="visited.has('runtime')" v-show="activeTab === 'runtime'">
          <RuntimeParamsPanel
            ref="runtimePanelRef"
            :settings="settings"
            @saved="reloadSettings"
            @dirty-change="runtimeDirty = $event"
          />
        </div>
        <div v-if="visited.has('proxy')" v-show="activeTab === 'proxy'">
          <ProxyPanel :settings="settings" @goto-runtime="gotoRuntime" />
        </div>
        <div v-if="visited.has('update')" v-show="activeTab === 'update'">
          <UpdateCheckPanel :settings="settings" @goto-runtime="gotoRuntime" />
        </div>
        <div v-if="visited.has('audit')" v-show="activeTab === 'audit'">
          <AuditPanel />
        </div>
        <div v-if="visited.has('appearance')" v-show="activeTab === 'appearance'">
          <AppearancePanel />
        </div>
        <div v-if="visited.has('security')" v-show="activeTab === 'security'">
          <TotpPanel />
        </div>
        <div v-if="visited.has('system')" v-show="activeTab === 'system'">
          <SystemInfoPanel />
        </div>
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
} from 'vue'
import type { Component } from 'vue'
import { onBeforeRouteLeave, onBeforeRouteUpdate, useRoute, useRouter } from 'vue-router'
import { ElMessageBox } from 'element-plus'
import {
  ArrowLeft,
  Brush,
  Connection,
  Document,
  Lock,
  Monitor,
  Operation,
  Refresh,
  Search,
} from '@element-plus/icons-vue'
import { authApi, settingsApi } from '@/api'
import { errMsg } from '@/api/http'
import type { SettingItem } from '@/api/types'
import { STARTUP_ONLY_KEYS } from '@/components/settings/fields'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { usePageHeader } from '@/composables/usePageHeader'
import SettingsNav, { type SettingsNavItem } from '@/components/settings/SettingsNav.vue'
import EmptyState from '@/components/common/EmptyState.vue'
import SkeletonBlock from '@/components/common/SkeletonBlock.vue'

/** 异步面板的首帧占位：轻量骨架，避免切分类时内容区空白闪烁 */
const PanelLoading = defineComponent({
  name: 'PanelLoading',
  setup() {
    return () =>
      h('div', { class: 'panel-loading', role: 'status', 'aria-label': '正在加载内容' }, [
        h(SkeletonBlock, { width: '32%', height: 18 }),
        h(SkeletonBlock, { height: 120, radius: 'var(--nx-radius-lg)' }),
        h(SkeletonBlock, { height: 120, radius: 'var(--nx-radius-lg)' }),
      ])
  },
})

/** 设置面板按需加载：120ms 内加载完成则不出现占位，避免快网络下闪一下骨架 */
const ASYNC_PANEL_DELAY = 120
const RuntimeParamsPanel = defineAsyncComponent({
  loader: () => import('@/components/settings/RuntimeParamsPanel.vue'),
  loadingComponent: PanelLoading,
  delay: ASYNC_PANEL_DELAY,
})
const ProxyPanel = defineAsyncComponent({
  loader: () => import('@/components/settings/ProxyPanel.vue'),
  loadingComponent: PanelLoading,
  delay: ASYNC_PANEL_DELAY,
})
const UpdateCheckPanel = defineAsyncComponent({
  loader: () => import('@/components/settings/UpdateCheckPanel.vue'),
  loadingComponent: PanelLoading,
  delay: ASYNC_PANEL_DELAY,
})
const AuditPanel = defineAsyncComponent({
  loader: () => import('@/components/settings/AuditPanel.vue'),
  loadingComponent: PanelLoading,
  delay: ASYNC_PANEL_DELAY,
})
const TotpPanel = defineAsyncComponent({
  loader: () => import('@/components/settings/TotpPanel.vue'),
  loadingComponent: PanelLoading,
  delay: ASYNC_PANEL_DELAY,
})
const SystemInfoPanel = defineAsyncComponent({
  loader: () => import('@/components/settings/SystemInfoPanel.vue'),
  loadingComponent: PanelLoading,
  delay: ASYNC_PANEL_DELAY,
})
const AppearancePanel = defineAsyncComponent({
  loader: () => import('@/components/settings/AppearancePanel.vue'),
  loadingComponent: PanelLoading,
  delay: ASYNC_PANEL_DELAY,
})

/** 设置分类名，用于侧栏/列表与 ?tab= 深链恢复 */
const TAB_NAMES = ['runtime', 'proxy', 'update', 'audit', 'appearance', 'security', 'system'] as const
type TabName = (typeof TAB_NAMES)[number]

interface SettingsTab {
  name: TabName
  label: string
  icon: Component
  group: 'config' | 'ops' | 'system'
  summary: string
  /** 设置首页搜索的补充关键词 */
  keywords: string
}

const SETTINGS_TABS: readonly SettingsTab[] = [
  {
    name: 'runtime',
    label: '运行参数',
    icon: Operation,
    group: 'config',
    summary: '网关、日志、计费等运行项',
    keywords: '网关 日志 计费 参数 端口 并发 超时',
  },
  {
    name: 'proxy',
    label: '代理管理',
    icon: Connection,
    group: 'config',
    summary: '出站代理与直连规则',
    keywords: '代理 直连 出站 网络',
  },
  {
    name: 'update',
    label: '更新检查',
    icon: Refresh,
    group: 'ops',
    summary: '版本检查频率与来源',
    keywords: '版本 更新 升级 GitHub',
  },
  {
    name: 'audit',
    label: '审计日志',
    icon: Document,
    group: 'ops',
    summary: '管理端操作记录',
    keywords: '审计 操作 登录 记录 日志',
  },
  {
    name: 'appearance',
    label: '外观',
    icon: Brush,
    group: 'system',
    summary: '主题模式、主题色、显示大小与界面密度',
    keywords: '外观 主题 主题色 颜色 皮肤 显示大小 字号 字体 大小 密度 紧凑 标准 宽松 深色 暗色 浅色 跟随系统',
  },
  {
    name: 'security',
    label: '安全',
    icon: Lock,
    group: 'system',
    summary: '两步验证与登录保护',
    keywords: '安全 密码 二次验证 TOTP 登录 验证码',
  },
  {
    name: 'system',
    label: '系统',
    icon: Monitor,
    group: 'system',
    summary: '版本、运行环境与反向代理诊断',
    keywords: '版本 运行环境 反向代理 诊断 状态 数据库 修改密码',
  },
]

const route = useRoute()
const router = useRouter()

const { isWide, isMobile } = useBreakpoint()
const { setHeader, clearHeader } = usePageHeader()

const runtimePanelRef = ref<InstanceType<typeof RuntimeParamsPanel> | null>(null)
const runtimeDirty = ref(0)
/** 运行参数是否有未保存修改：面板未就绪时回退到 dirty-change 事件计数 */
function runtimeHasUnsaved(): boolean {
  return runtimePanelRef.value?.isDirty ?? runtimeDirty.value > 0
}
const activeTab = ref<TabName>('runtime')
/** 窄屏是否停在分类列表；宽屏忽略此值 */
const navListOpen = ref(true)
/** 首次进入详情后才挂载面板，之后用 v-show 隐藏，返回列表不丢未保存状态 */
const contentReady = ref(false)
const keyword = ref('')
const totpEnabled = ref<boolean | null>(null)

/** 已访问过的分类才挂载，避免一次性渲染全部设置面板 */
const visited = reactive(new Set<TabName>(['runtime']))
const settings = ref<SettingItem[]>([])
/** 手动刷新 / 重试按钮的 loading（不再用于整页蒙层） */
const settingsLoading = ref(false)
/** 首次进入且尚无数据：只渲染内容区骨架 */
const firstLoading = ref(true)
const loadError = ref('')

const showHome = computed(() => !isWide.value && navListOpen.value)
const showContent = computed(() => isWide.value || (contentReady.value && !navListOpen.value))
const contentMounted = computed(() => isWide.value || contentReady.value)

const currentTab = computed<SettingsTab>(
  () => SETTINGS_TABS.find((t) => t.name === activeTab.value) ?? SETTINGS_TABS[0],
)

/** 模块名：与路由表 meta.title 同源，用于桌面端面包屑首项 */
const moduleTitle = computed(() => (typeof route.meta.title === 'string' ? route.meta.title : '系统设置'))

// 详情态：子页标题进顶栏（桌面端作面包屑「系统设置 / 运行参数」），
// 手机端额外挂返回动作，替代正文里的「全部设置」
watch(
  [isMobile, showContent, currentTab],
  () => {
    if (showContent.value) {
      setHeader({
        title: currentTab.value.label,
        breadcrumb: [moduleTitle.value, currentTab.value.label],
        // 说明在所有断点都进顶栏（唯一说明位），避免仅手机端可见
        help: currentTab.value.summary,
        back: isMobile.value ? { label: '返回全部设置', action: goHome } : undefined,
      })
    } else {
      clearHeader()
    }
  },
  { immediate: true },
)

onBeforeUnmount(clearHeader)

const needsRestart = (it: SettingItem) => it.restart_required || STARTUP_ONLY_KEYS.has(it.key)
const hotCount = computed(() => settings.value.filter((it) => !needsRestart(it)).length)
const restartCount = computed(() => settings.value.filter((it) => needsRestart(it)).length)
const envCount = computed(() => settings.value.filter((it) => it.source === 'env').length)

const defaultProxyId = computed(() => {
  const v = settings.value.find((it) => it.key === 'proxy.default_proxy_id')?.value
  return typeof v === 'string' ? v.trim() : ''
})

const updateEnabled = computed(() => {
  const v = settings.value.find((it) => it.key === 'update_check.enabled')?.value
  return v === true || v === 'true'
})

/** 分类行尾状态：只展示已有数据，避免为了状态额外请求一堆接口 */
function categoryStatus(t: SettingsTab): Pick<SettingsNavItem, 'status' | 'tone'> {
  if (t.name === 'runtime') {
    if (runtimeDirty.value > 0) return { status: `未保存 ${runtimeDirty.value}`, tone: 'warning' }
    return settings.value.length ? { status: `${settings.value.length} 项`, tone: 'neutral' } : {}
  }
  if (t.name === 'proxy') {
    if (!settings.value.length) return {}
    return defaultProxyId.value
      ? { status: '默认代理已设', tone: 'success' }
      : { status: '默认直连', tone: 'neutral' }
  }
  if (t.name === 'update') {
    if (!settings.value.length) return {}
    return updateEnabled.value
      ? { status: '自动检查开', tone: 'success' }
      : { status: '自动检查关', tone: 'neutral' }
  }
  if (t.name === 'appearance') {
    return { status: '仅本机', tone: 'neutral' }
  }
  if (t.name === 'security') {
    if (totpEnabled.value === null) return {}
    return totpEnabled.value
      ? { status: '已启用', tone: 'success' }
      : { status: '未启用', tone: 'warning' }
  }
  return {}
}

const navItems = computed<SettingsNavItem[]>(() =>
  SETTINGS_TABS.map((t) => ({
    key: t.name,
    label: t.label,
    icon: t.icon,
    desc: t.summary,
    group: t.group,
    ...categoryStatus(t),
  })),
)

const filteredNavItems = computed<SettingsNavItem[]>(() => {
  const q = keyword.value.trim().toLowerCase()
  if (!q) return navItems.value
  return navItems.value.filter((it) => {
    const tab = SETTINGS_TABS.find((t) => t.name === it.key)
    const haystack = `${it.label} ${it.desc ?? ''} ${tab?.keywords ?? ''}`.toLowerCase()
    return haystack.includes(q)
  })
})

/** 从 URL query 解析页签；非法或缺失返回 null */
function tabFromQuery(): TabName | null {
  const raw = route.query.tab
  const v = typeof raw === 'string' ? raw : ''
  return (TAB_NAMES as readonly string[]).includes(v) ? (v as TabName) : null
}

function queryWithoutTab() {
  const q = { ...route.query }
  delete q.tab
  return q
}

function scrollMainTop() {
  nextTick(() => {
    document.getElementById('main')?.scrollTo({ top: 0, behavior: scrollBehavior() })
  })
}

async function loadSettings() {
  settingsLoading.value = true
  loadError.value = ''
  try {
    settings.value = await settingsApi.view()
  } catch (e) {
    loadError.value = errMsg(e)
  } finally {
    settingsLoading.value = false
    firstLoading.value = false
  }
}

/**
 * 面板保存后的静默重取：不点亮刷新按钮、不遮挡表单，
 * 避免用户点「保存」后整块表单被 loading 盖住。
 */
async function reloadSettings() {
  loadError.value = ''
  try {
    settings.value = await settingsApi.view()
  } catch (e) {
    loadError.value = errMsg(e)
  }
}

/** 侧栏行尾的安全状态；失败静默，不影响设置页主体 */
async function loadTotpStatus() {
  try {
    const s = await authApi.totpStatus()
    totpEnabled.value = !!s.enabled
  } catch {
    totpEnabled.value = null
  }
}

/** 手动刷新：有未保存修改时先确认，避免一键丢弃 */
async function refreshSettings() {
  if (runtimeHasUnsaved()) {
    try {
      await ElMessageBox.confirm(
        '刷新会重新读取服务端配置并丢弃「运行参数」中尚未保存的修改。继续刷新吗？',
        '未保存的修改',
        {
          type: 'warning',
          confirmButtonText: '丢弃并刷新',
          cancelButtonText: '取消',
          closeOnClickModal: false,
        },
      )
    } catch {
      return
    }
  }
  await loadSettings()
}

/** 分类间切换：未保存修改仍保留在已挂载的面板里，只做提醒不强制丢弃 */
async function onBeforeLeave(): Promise<boolean> {
  const dirty = runtimeHasUnsaved()
  if (!dirty) return true
  try {
    await ElMessageBox.confirm(
      '「运行参数」存在未保存的修改，切换后仍会保留，但不会自动保存。仍要切换吗？',
      '未保存的修改',
      {
        type: 'warning',
        confirmButtonText: '仍要切换',
        cancelButtonText: '留在本页',
        closeOnClickModal: false,
      },
    )
    return true
  } catch {
    return false
  }
}

/** 返回设置列表：同样保留已挂载的运行参数面板，不丢未保存修改 */
async function onBeforeHome(): Promise<boolean> {
  const dirty = runtimeHasUnsaved()
  if (!dirty) return true
  try {
    await ElMessageBox.confirm(
      '「运行参数」存在未保存的修改，返回列表后仍会保留，可稍后继续编辑。仍要返回吗？',
      '未保存的修改',
      {
        type: 'warning',
        confirmButtonText: '返回列表',
        cancelButtonText: '继续编辑',
        closeOnClickModal: false,
      },
    )
    return true
  } catch {
    return false
  }
}

/** 切换设置分类；返回是否切换成功 */
async function switchTab(name: TabName): Promise<boolean> {
  if (name === activeTab.value) return true
  if (!(await onBeforeLeave())) return false
  activeTab.value = name
  visited.add(name)
  return true
}

/** 从代理/更新检查面板直达运行参数 */
function gotoRuntime() {
  void onNavSelect('runtime')
}

/** 选择分类：窄屏列表 → 详情，宽屏只切换右侧内容 */
async function onNavSelect(name: string) {
  if (!(TAB_NAMES as readonly string[]).includes(name)) return
  const target = name as TabName
  const fromHome = !isWide.value && navListOpen.value
  if (!(await switchTab(target))) return

  if (isWide.value) {
    await router.replace({ query: { ...route.query, tab: target } })
  } else {
    contentReady.value = true
    navListOpen.value = false
    if (fromHome) await router.push({ query: { ...route.query, tab: target } })
    else await router.replace({ query: { ...route.query, tab: target } })
  }
  scrollMainTop()
}

/** 返回设置首页：用 replace 保证「全部设置」始终回到列表，而不是上一条分类 */
async function goHome() {
  if (!(await onBeforeHome())) return
  navListOpen.value = true
  await router.replace({ query: queryWithoutTab() })
  scrollMainTop()
}

/**
 * 同一路由仅 query 变化（浏览器前进后退、顶栏「外观设置」等）时，
 * 也要走运行参数未保存确认；设置页内部切分类已先 switchTab，activeTab 已更新，不重复弹窗。
 */
onBeforeRouteUpdate(async (to) => {
  const raw = to.query.tab
  const target =
    typeof raw === 'string' && (TAB_NAMES as readonly string[]).includes(raw)
      ? (raw as TabName)
      : null
  if (target && target !== activeTab.value) return onBeforeLeave()
  return true
})

/** 离开设置页时同样保护未保存修改（SPA 路由跳转） */
onBeforeRouteLeave(async () => {
  if (!runtimeHasUnsaved()) return true
  try {
    await ElMessageBox.confirm(
      '「运行参数」存在未保存的修改。离开后这些修改会丢失，仍要离开吗？',
      '未保存的修改',
      {
        type: 'warning',
        confirmButtonText: '仍要离开',
        cancelButtonText: '留在本页',
        closeOnClickModal: false,
      },
    )
    return true
  } catch {
    return false
  }
})

/** 浏览器前进/后退或外部深链改变 ?tab 时，同步列表/详情形态 */
watch(
  () => route.query.tab,
  (raw) => {
    const v = typeof raw === 'string' && (TAB_NAMES as readonly string[]).includes(raw)
      ? (raw as TabName)
      : null
    if (v) {
      if (v !== activeTab.value) {
        activeTab.value = v
        visited.add(v)
        if (!isWide.value) {
          contentReady.value = true
          scrollMainTop()
        }
      }
      if (!isWide.value) navListOpen.value = false
      return
    }
    if (!isWide.value) navListOpen.value = true
  },
)

// 宽屏进入过详情后保留面板实例；缩回窄屏时按 URL 决定停在列表还是详情
watch(isWide, (wide) => {
  if (wide) contentReady.value = true
  else navListOpen.value = !tabFromQuery()
})

onMounted(() => {
  const initial = tabFromQuery()
  const raw = route.query.tab
  // query 中存在但非法 → 移除 tab 参数避免污染 URL
  if (typeof raw === 'string' && !initial) {
    void router.replace({ query: queryWithoutTab() })
  }
  if (initial) {
    activeTab.value = initial
    visited.add(initial)
  }
  contentReady.value = isWide.value || !!initial
  // 窄屏：无 tab 时停在分组列表；深链/刷新带 tab 时直接进入详情
  if (!isWide.value) navListOpen.value = !initial
  void loadSettings()
  void loadTotpStatus()
})
</script>

<style scoped>
.page-head-copy {
  min-width: 0;
}

/* 首次加载骨架：只占内容区（不铺蒙层），块宽由 SkeletonBlock 自身控制 */
.settings-skeleton {
  display: grid;
  gap: var(--nx-space-4);
  width: 100%;
  min-width: 0;
}
/* ---------- 手机/平板设置首页 ---------- */
.settings-home {
  width: 100%;
  max-width: 680px;
  margin: 0 auto;
}

.settings-home-tools {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  margin-bottom: var(--nx-space-3);
}

.settings-search {
  flex: 1;
  min-width: 0;
}

.settings-refresh {
  flex: none;
  width: var(--nx-touch);
  height: var(--nx-touch);
}

.settings-summary {
  display: flex;
  flex-wrap: wrap;
  gap: var(--nx-space-1) var(--nx-space-3);
  margin: 0 0 var(--nx-space-4);
  padding: 0 var(--nx-space-1);
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  font-variant-numeric: tabular-nums;
}

.settings-summary b {
  color: var(--nx-text-2);
  font-weight: 600;
}

.settings-home-hint {
  margin: var(--nx-space-4) var(--nx-space-1) 0;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
}

/* ---------- 宽屏双栏 / 窄屏详情 ---------- */
.settings-layout {
  display: grid;
  grid-template-columns: 232px minmax(0, 1fr);
  gap: var(--nx-space-5);
  align-items: start;
}

.settings-layout:not(.is-wide) {
  grid-template-columns: minmax(0, 1fr);
}

.settings-side {
  position: sticky;
  top: var(--nx-space-4);
  min-width: 0;
}
.settings-side :deep(.settings-nav.is-wide) {
  position: static;
  top: auto;
}

.settings-content {
  min-width: 0;
}

/* 卡片边界/圆角/投影一律由全局 .el-card 与 --nx-card-* 提供，页面不再覆写 */
.set-page :deep(.section-card > .el-card__header) {
  border-bottom-color: var(--nx-border-subtle);
}

.settings-detail-head {
  margin-bottom: var(--nx-space-4);
}

.settings-detail-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--nx-space-2);
  margin-bottom: var(--nx-space-1);
}

.settings-back {
  min-height: var(--nx-touch);
  padding-left: 0;
  font-size: var(--nx-font-small);
}

.settings-detail-bar.is-mobile {
  justify-content: space-between;
}
.settings-detail-bar.is-mobile > .el-button {
  margin-left: auto;
}
.settings-side-search {
  margin-bottom: var(--nx-space-3);
}

.settings-detail-title {
  display: flex;
  align-items: center;
  gap: var(--nx-space-3);
  min-width: 0;
}

.settings-detail-icon {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  width: var(--nx-touch);
  height: var(--nx-touch);
  border-radius: var(--nx-radius-md);
  background: var(--nx-accent-soft);
  color: var(--nx-accent-hover);
  font-size: var(--nx-font-lg);
}

.settings-detail-copy {
  min-width: 0;
}

.settings-detail-copy h2 {
  margin: 0;
  color: var(--nx-text);
  font-size: var(--nx-font-page-title);
  font-weight: 600;
  line-height: 1.35;
}

.settings-detail-copy p {
  margin: 2px 0 0;
  overflow: hidden;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.4;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.settings-dirty {
  flex: none;
  margin-left: auto;
}

.load-error {
  margin-bottom: var(--nx-space-4);
}

.load-error-body {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--nx-space-3);
  width: 100%;
}

.err-text {
  font-size: var(--nx-font-small);
  word-break: break-all;
}

@media (max-width: 1099px) {
  /* 详情头部吸顶：滚到表单深处仍能看到当前分类与返回入口 */
  .settings-detail-head {
    position: sticky;
    top: 0;
    z-index: 3;
    margin: 0 0 var(--nx-space-4);
    padding: var(--nx-space-1) 0 var(--nx-space-2);
    background: var(--nx-canvas);
  }

  .settings-content {
    padding-bottom: calc(var(--nx-space-6) + var(--nx-safe-bottom));
  }
}

@media (max-width: 839px) {
  /* 手机详情：标题在顶栏，正文只留一行刷新，滚动时不再吸顶 */
  .settings-detail-head {
    position: static;
    margin: 0 0 var(--nx-space-3);
    padding: 0;
    background: transparent;
  }
}

@media (max-width: 599px) {
  .settings-home {
    max-width: none;
  }

  .settings-summary {
    gap: var(--nx-space-1) var(--nx-space-3);
  }

  .settings-detail-title {
    gap: var(--nx-space-3);
  }

  .settings-detail-copy h2 {
    font-size: var(--nx-font-title);
  }

  .settings-detail-copy p {
    max-width: 60vw;
  }

  .load-error-body {
    align-items: flex-start;
    flex-direction: column;
  }
}
</style>