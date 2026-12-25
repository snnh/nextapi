<template>
  <a class="skip-link" href="#main">跳到主内容</a>
  <el-container class="layout" :class="{ 'layout-phone': isPhone }">
    <el-aside
      v-if="!isPhone"
      :width="asideWidth"
      class="aside"
      :class="{ 'aside-rail': isRail }"
      id="app-nav"
      aria-label="主导航"
    >
      <div class="aside-inner">
        <div class="brand" :class="{ 'brand-collapsed': isRail || collapsed }">
          <AppLogo class="brand-mark" :size="32" />
          <div v-show="!isRail && !collapsed" class="brand-text">
            <strong>NextAPI</strong><small>网关控制台</small>
          </div>
        </div>

        <!-- 平板/小屏笔记本：图标 + 短标签的窄侧栏 -->
        <nav v-if="isRail" class="rail-menu" aria-label="模块导航">
          <RouterLink
            v-for="m in menus"
            :key="m.path"
            :to="m.path"
            class="rail-item"
            :class="{ 'is-active': active === m.path }"
            :aria-current="active === m.path ? 'page' : undefined"
          >
            <el-icon><component :is="m.icon" /></el-icon>
            <span>{{ m.short }}</span>
          </RouterLink>
        </nav>

        <!-- 桌面：完整侧栏，可收起为图标栏 -->
        <el-menu
          v-else
          :default-active="active"
          router
          :collapse="collapsed"
          :collapse-transition="false"
          class="menu"
          popper-class="aside-menu-popup"
        >
          <el-menu-item v-for="m in menus" :key="m.path" :index="m.path" :title="m.title">
            <el-icon><component :is="m.icon" /></el-icon>
            <template #title><span>{{ m.title }}</span></template>
          </el-menu-item>
        </el-menu>

        <div v-show="!isRail && !collapsed" class="aside-version">v{{ version }}</div>
      </div>
    </el-aside>

    <el-container>
      <el-header class="header">
        <!-- 内层与 .page 同宽同边距，让顶栏左右基线对齐内容区 -->
        <div class="header-inner">
          <div class="header-left">
            <el-button
              v-if="isMobile && header?.back"
              class="header-back"
              link
              :icon="ArrowLeft"
              :title="header.back.label"
              :aria-label="header.back.label"
              @click="header.back.action()"
            />
            <el-button
              v-if="isDesktop"
              class="collapse-btn"
              link
              :icon="menuBtnIcon"
              :title="collapsed ? '展开侧栏' : '收起侧栏'"
              :aria-label="collapsed ? '展开侧栏' : '收起侧栏'"
              :aria-expanded="!collapsed"
              aria-controls="app-nav"
              @click="toggleCollapsed"
            />
            <!-- 桌面端：模块名 / 当前子页；手机端只显示当前页名 -->
            <h1 class="page-title" tabindex="-1">
              <span class="page-title-main">{{ pageTitle }}</span>
              <template v-if="subTitle">
                <span class="page-title-sep" aria-hidden="true">/</span>
                <span class="page-title-sub">{{ subTitle }}</span>
              </template>
            </h1>
            <!-- 页面说明：各断点都渲染（正文里的 page-desc 在手机端会隐藏，这里始终可达） -->
            <span v-if="header?.help" class="header-help">
              <HelpTip :content="header.help" aria-label="页面说明" />
            </span>
          </div>
          <div class="header-right">
            <SystemStatusBadge />
            <span v-if="!isPhone" class="density-slot"><DensityToggle /></span>
            <ThemeToggle />
            <el-dropdown @command="onCommand" trigger="click">
              <el-button class="user" link :aria-label="`用户菜单：${auth.username ?? 'admin'}`">
                <el-icon><UserFilled /></el-icon>
                <span class="username">{{ auth.username ?? 'admin' }}</span>
                <el-icon><ArrowDown /></el-icon>
              </el-button>
              <template #dropdown>
                <el-dropdown-menu>
                  <el-dropdown-item command="password">修改密码</el-dropdown-item>
                  <el-dropdown-item command="logout" divided>退出登录</el-dropdown-item>
                </el-dropdown-menu>
              </template>
            </el-dropdown>
          </div>
        </div>
      </el-header>
      <el-main id="main" class="main" :class="{ 'main-phone': isPhone }" tabindex="-1">
        <router-view />
      </el-main>
    </el-container>
  </el-container>

  <!-- 手机：底部主导航，4 个模块一屏直达 -->
  <nav v-if="isPhone" class="bottom-nav" aria-label="主导航">
    <RouterLink
      v-for="m in menus"
      :key="m.path"
      :to="m.path"
      class="bottom-item"
      :class="{ 'is-active': active === m.path }"
      :aria-current="active === m.path ? 'page' : undefined"
    >
      <el-icon><component :is="m.icon" /></el-icon>
      <span>{{ m.short }}</span>
    </RouterLink>
  </nav>

  <ChangePwdDialog ref="pwdDlg" />
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import { ElMessageBox } from 'element-plus'
import { ArrowDown, ArrowLeft, Expand, Fold, UserFilled } from '@element-plus/icons-vue'
import { useAuthStore } from '@/stores/auth'
import { systemApi } from '@/api'
import ChangePwdDialog from '@/components/common/ChangePwdDialog.vue'
import HelpTip from '@/components/common/HelpTip.vue'
import SystemStatusBadge from '@/components/common/SystemStatusBadge.vue'
import ThemeToggle from '@/components/common/ThemeToggle.vue'
import DensityToggle from '@/components/common/DensityToggle.vue'
import AppLogo from '@/components/common/AppLogo.vue'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { usePageHeader } from '@/composables/usePageHeader'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()

//  信息架构：4 个模块平铺，菜单项与路由表同源（router/index.ts 的 meta.title/icon）
interface MenuItem {
  path: string
  title: string
  short: string
  icon: string
}

const NAV_SHORT: Record<string, string> = {
  '/usage': '用量',
  '/models': '模型',
  '/keys': '密钥',
  '/settings': '设置',
}

const menus = computed<MenuItem[]>(() => {
  const root = router.options.routes.find((r) => r.path === '/')
  return (root?.children ?? [])
    .filter((c) => typeof c.path === 'string' && c.meta?.title)
    .map((c) => {
      const path = `/${c.path}`
      return {
        path,
        title: c.meta!.title as string,
        short: NAV_SHORT[path] ?? (c.meta!.title as string),
        icon: (c.meta!.icon as string) ?? 'Menu',
      }
    })
})

const active = computed(() => route.path)
const NAV_COLLAPSED_KEY = 'nextapi.nav.collapsed'
const collapsed = ref(readCollapsed())
const pwdDlg = ref<InstanceType<typeof ChangePwdDialog>>()

const { isPhone, isDesktop, isMobile } = useBreakpoint()
const { header } = usePageHeader()
/** 模块名：来自路由表 meta.title，不随子页切换变化 */
const moduleTitle = computed(() => (typeof route.meta.title === 'string' ? route.meta.title : ''))
/** 手机子页详情显示当前页名；桌面端显示模块名（子页挂在面包屑尾项） */
const pageTitle = computed(
  () => (isMobile.value && header.value?.title) || moduleTitle.value || '',
)
/**
 * 桌面端子页线索（面包屑尾项）：
 * 优先用页面注册的 breadcrumb（自动省略与模块名重复的首项），否则退回 header.title。
 */
const subTitle = computed(() => {
  if (isMobile.value) return ''
  const h = header.value
  if (!h) return ''
  if (h.breadcrumb?.length) {
    return h.breadcrumb.filter((s, i) => !!s && !(i === 0 && s === moduleTitle.value)).join(' / ')
  }
  return h.title && h.title !== moduleTitle.value ? h.title : ''
})
/**
 * 浏览器标签标题：桌面端「模块 · 子页」，手机端补上模块名便于多标签区分。
 * 非 MainLayout 页面（如 /login）由 router/index.ts 的 afterEach 兜底。
 */
const docTitle = computed(() => {
  const child = isMobile.value ? (header.value?.title ?? '') : subTitle.value
  if (moduleTitle.value && child && child !== moduleTitle.value) {
    return `${moduleTitle.value} · ${child}`
  }
  return moduleTitle.value || child
})
watch(
  docTitle,
  (t) => {
    document.title = t ? `${t} · NextAPI` : 'NextAPI'
  },
  { immediate: true, flush: 'post' },
)
/** 平板/小屏笔记本走窄图标栏；桌面才显示可折叠的完整侧栏 */
const isRail = computed(() => !isPhone.value && !isDesktop.value)
const asideWidth = computed(() => (isDesktop.value ? (collapsed.value ? '64px' : '220px') : '76px'))

function readCollapsed(): boolean {
  try {
    return localStorage.getItem(NAV_COLLAPSED_KEY) === '1'
  } catch {
    return false
  }
}
function saveCollapsed(v: boolean) {
  try {
    localStorage.setItem(NAV_COLLAPSED_KEY, v ? '1' : '0')
  } catch {
    /* 忽略：隐私模式等场景 localStorage 不可用 */
  }
}

// 路由切换：把滚动容器 #main 复位；带 hash 时滚到目标锚点（如 #usage-logs）
async function resetMainScroll() {
  await nextTick()
  const main = document.getElementById('main')
  if (!main) return
  if (route.hash) {
    const target = document.getElementById(route.hash.slice(1))
    if (target) {
      target.scrollIntoView({ block: 'start' })
      return
    }
  }
  main.scrollTop = 0
  // 读屏用户需要知道页面已切换：把焦点移到页面标题（不触发滚动）
  document.querySelector<HTMLElement>('h1.page-title')?.focus({ preventScroll: true })
}

watch(() => `${route.path}|${route.hash}`, resetMainScroll, { immediate: true, flush: 'post' })

// 侧栏底部版本号（来自后端真实二进制版本，失败静默）
const version = ref('')
onMounted(async () => {
  try {
    version.value = (await systemApi.version()).version
  } catch {
    /* 忽略：版本号仅为展示 */
  }
})

const menuBtnIcon = computed(() => (collapsed.value ? Expand : Fold))

function toggleCollapsed() {
  collapsed.value = !collapsed.value
  saveCollapsed(collapsed.value)
}

async function onCommand(cmd: string) {
  if (cmd === 'logout') {
    try {
      await ElMessageBox.confirm('确认退出登录？', '提示', { type: 'warning' })
    } catch {
      return
    }
    auth.logout()
    router.push('/login')
  } else if (cmd === 'password') {
    pwdDlg.value?.open()
  }
}
</script>

<style scoped>
.layout {
  height: 100%;
  background: var(--nx-canvas);
}

/* ---------- 侧栏：跟随主题，无阴影 ---------- */
.aside {
  position: relative;
  background: var(--nx-sidebar-bg);
  border-right: 1px solid var(--nx-sidebar-border);
  transition: width var(--nx-dur-slow) var(--nx-ease);
  overflow: hidden;
  flex-shrink: 0;
}
.aside-inner {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
}
.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 18px;
  white-space: nowrap;
  flex-shrink: 0;
}
.brand-collapsed {
  justify-content: center;
  padding: 18px 0;
}
.brand-mark {
  display: block;
  flex-shrink: 0;
}
.brand strong {
  display: block;
  font-size: calc(15px * var(--nx-font-scale));
  letter-spacing: 0.2px;
  color: var(--nx-sidebar-strong);
}
.brand small {
  display: block;
  margin-top: 2px;
  color: var(--nx-sidebar-muted);
  font-size: var(--nx-font-caption);
}
.menu {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  border-right: none;
  padding: 4px 8px;
  --el-menu-item-height: 44px;
  --el-menu-bg-color: transparent;
  --el-menu-text-color: var(--nx-sidebar-text);
  --el-menu-active-color: var(--nx-sidebar-strong);
  --el-menu-hover-bg-color: var(--nx-sidebar-hover);
  --el-menu-hover-text-color: var(--nx-sidebar-strong);
}
.aside-version {
  flex-shrink: 0;
  padding: 12px 0 14px;
  text-align: center;
  color: var(--nx-sidebar-muted);
  font-size: var(--nx-font-caption);
  letter-spacing: 0.3px;
  user-select: none;
}
.menu :deep(.el-menu-item) {
  border-radius: var(--nx-radius);
  margin: 2px 0;
}
.menu :deep(.el-menu-item:hover) {
  background-color: var(--nx-sidebar-hover);
  color: var(--nx-sidebar-strong);
}
.menu :deep(.el-menu-item.is-active) {
  background-color: var(--nx-sidebar-active-bg);
  color: var(--nx-sidebar-active-text);
  font-weight: 600;
}
.menu :deep(.el-menu-item:focus-visible) {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: -2px;
}

/* ---------- 平板/小屏笔记本：图标 + 短标签 ---------- */
.aside-rail .brand {
  padding: 16px 0;
}
.rail-menu {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 4px;
  min-height: 0;
  padding: 4px 8px;
  overflow-y: auto;
}
.rail-item {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 3px;
  min-height: 58px;
  padding: 6px 4px;
  border-radius: var(--nx-radius-md);
  color: var(--nx-sidebar-text);
  font-size: var(--nx-font-caption);
  line-height: 1.2;
  text-decoration: none;
  transition: background-color var(--nx-dur-fast) var(--nx-ease),
    color var(--nx-dur-fast) var(--nx-ease);
}
.rail-item :deep(.el-icon) {
  font-size: 20px;
}
.rail-item:hover {
  background: var(--nx-sidebar-hover);
  color: var(--nx-sidebar-strong);
}
.rail-item.is-active {
  background: var(--nx-sidebar-active-bg);
  color: var(--nx-sidebar-active-text);
  font-weight: 600;
}
.rail-item:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: -2px;
}

/* ---------- 顶栏 ---------- */
.header {
  background: var(--nx-surface);
  border-bottom: 1px solid var(--nx-border);
  display: flex;
  align-items: center;
  height: calc(var(--nx-header-h) + var(--nx-safe-top));
  padding: var(--nx-safe-top) 0 0;
  transition: background-color var(--nx-dur-base) var(--nx-ease),
    border-color var(--nx-dur-base) var(--nx-ease);
}
/* 顶栏内容与 .page 同宽同边距：1440 上限 + 32 / 中屏 24 / 手机 16 */
.header-inner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--nx-space-4);
  width: 100%;
  max-width: 1440px;
  min-width: 0;
  margin: 0 auto;
  padding: 0 calc(var(--nx-page-pad) + var(--nx-safe-right)) 0 calc(var(--nx-page-pad) + var(--nx-safe-left));
}
.header-left {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}
.header-right {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}
.density-slot {
  display: inline-flex;
}
.header-back {
  width: 36px;
  height: 36px;
  margin-right: 2px;
  padding: 0;
  color: var(--nx-text-2);
  font-size: 18px;
}
.header-back:hover {
  color: var(--nx-text);
  background: var(--nx-hover);
}
.header-help {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  min-width: 32px;
  min-height: 32px;
  margin-left: 2px;
  color: var(--nx-text-3);
  font-size: 16px;
}
.header-help :deep(.help-tip-icon) {
  font-size: 17px;
}
.collapse-btn {
  width: var(--el-component-size);
  height: var(--el-component-size);
  padding: 0;
  font-size: var(--el-font-size-large);
  color: var(--nx-text-2);
  border-radius: 50%;
}
.collapse-btn:hover {
  background: var(--nx-hover);
  color: var(--nx-text);
}
.page-title {
  display: flex;
  align-items: baseline;
  gap: 8px;
  min-width: 0;
  margin: 0;
  font-size: var(--nx-font-page-title);
  font-weight: 600;
  color: var(--nx-text);
  white-space: nowrap;
}
.page-title-main,
.page-title-sub {
  /* flex 子项默认 min-width:auto，不置 0 时省略号不生效 */
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.page-title-sep {
  flex: none;
  color: var(--nx-text-placeholder);
  font-weight: 400;
}
/* 面包屑尾项：字号同 h1，权重略轻，与模块名形成层级 */
.page-title-sub {
  color: var(--nx-text-2);
  font-weight: 500;
}
/* 非交互元素：程序化聚焦用于读屏播报，不显示焦点环 */
.page-title:focus {
  outline: none;
}
.user {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: auto;
  padding: 0;
  color: var(--nx-text-2);
}
.user:hover {
  color: var(--nx-text);
  background: transparent;
}
.main {
  padding: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  background: var(--nx-canvas);
  outline: none;
}
.main-phone {
  padding-bottom: calc(var(--nx-navbar-h) + var(--nx-safe-bottom));
}

/* ---------- 手机：底部主导航 ---------- */
.bottom-nav {
  position: fixed;
  right: 0;
  bottom: 0;
  left: 0;
  z-index: var(--nx-z-nav);
  display: grid;
  /* 菜单数量由路由表驱动，不写死列数 */
  grid-auto-flow: column;
  grid-auto-columns: minmax(0, 1fr);
  height: calc(var(--nx-navbar-h) + var(--nx-safe-bottom));
  padding: 4px calc(8px + var(--nx-safe-right)) calc(4px + var(--nx-safe-bottom))
    calc(8px + var(--nx-safe-left));
  border-top: 1px solid var(--nx-border-subtle);
  background: var(--nx-surface);
  box-shadow: var(--nx-shadow-bar);
}
.bottom-item {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 2px;
  min-width: 0;
  border-radius: var(--nx-radius-md);
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  font-weight: 500;
  line-height: 1.2;
  text-decoration: none;
  transition: background-color var(--nx-dur-fast) var(--nx-ease),
    color var(--nx-dur-fast) var(--nx-ease);
}
.bottom-item :deep(.el-icon) {
  font-size: 21px;
}
.bottom-item:hover {
  color: var(--nx-text);
  background: var(--nx-hover);
}
.bottom-item.is-active {
  /* 激活态只改颜色/底色/描边，不跳字重，避免点击时标签宽度抖动 */
  color: var(--nx-accent-hover);
  background: var(--nx-accent-soft);
  box-shadow: inset 0 0 0 1px var(--nx-accent-200);
}
.bottom-item:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: -2px;
}

/* 移动端顶栏图标按钮统一 40px 触控高度 */
@media (max-width: 839px) {
  .header-back {
    width: var(--nx-touch);
    height: var(--nx-touch);
  }
  .header-help {
    min-width: var(--nx-touch);
    min-height: var(--nx-touch);
  }
  .user {
    min-height: var(--nx-touch);
  }
}

@media (max-width: 599px) {
  .user {
    padding: 0 4px;
  }
  .header-left {
    gap: 0;
  }
  .header-back {
    margin-right: 2px;
  }
  .header-right {
    gap: 4px;
  }
  .page-title {
    font-size: var(--nx-font-title);
  }
}
@media (max-width: 400px) {
  .username {
    display: none;
  }
}
</style>

<!-- 收起态（仅图标）菜单项提示浮层渲染到 body，需非 scoped 才能命中 -->
<style>
.aside-menu-popup.el-popper {
  border: 1px solid var(--nx-border);
  border-radius: var(--nx-radius);
  padding: 4px;
  background: var(--nx-floating);
  box-shadow: var(--nx-shadow-pop);
}
.aside-menu-popup .el-menu--popup {
  background-color: var(--nx-floating);
  min-width: 160px;
  padding: 0;
}
.aside-menu-popup .el-menu-item {
  border-radius: var(--nx-radius-sm);
  margin: 2px 4px;
  color: var(--nx-sidebar-text);
}
.aside-menu-popup .el-menu-item:hover {
  background-color: var(--nx-sidebar-hover);
  color: var(--nx-sidebar-strong);
}
.aside-menu-popup .el-menu-item.is-active {
  background-color: var(--nx-sidebar-active-bg);
  color: var(--nx-sidebar-active-text);
}
.aside-menu-popup .el-popper__arrow::before {
  background-color: var(--nx-floating) !important;
  border-color: var(--nx-border) !important;
}
</style>
