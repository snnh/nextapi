// 路由表（已冻结：路径与页面文件一一对应）+ 登录守卫
// history base 取部署前缀（<base href>），支持根路径与子路径反代
import { ref } from 'vue'
import { createRouter, createWebHistory, type RouteRecordRaw } from 'vue-router'
import { ElMessage } from 'element-plus'
import { useAuthStore } from '@/stores/auth'
import { appBase } from '@/utils/base'

/**
 * 全局导航进行中状态：MainLayout 顶栏进度条消费。
 * - 延迟 NAV_SHOW_DELAY 才置真，缓存命中/秒开的跳转不会闪一下进度条；
 * - afterEach 在异步页面组件解析完成后才触发，因此复位时机与「页面真正就绪」一致；
 * - 被守卫中断或加载出错时同样复位（afterEach 带 failure / onError）。
 */
export const navPending = ref(false)

const NAV_SHOW_DELAY = 120
let navShowTimer: ReturnType<typeof setTimeout> | null = null
/** 在途导航目标计数（同一路径可能并发多次）；全部结束才隐藏进度条 */
const pendingTargets = new Map<string, number>()

function beginNav(target: string) {
  pendingTargets.set(target, (pendingTargets.get(target) ?? 0) + 1)
  if (navPending.value || navShowTimer) return
  navShowTimer = setTimeout(() => {
    navShowTimer = null
    navPending.value = true
  }, NAV_SHOW_DELAY)
}

function endNav(target?: string) {
  if (target === undefined) {
    // onError 等无法匹配具体目标时清空所有在途导航
    pendingTargets.clear()
  } else {
    const n = pendingTargets.get(target) ?? 0
    if (n <= 1) pendingTargets.delete(target)
    else pendingTargets.set(target, n - 1)
  }
  if (pendingTargets.size > 0) return
  if (navShowTimer) {
    clearTimeout(navShowTimer)
    navShowTimer = null
  }
  navPending.value = false
}

const routes: RouteRecordRaw[] = [
  {
    path: '/login',
    name: 'login',
    component: () => import('@/views/Login.vue'),
    meta: { title: '登录', public: true },
  },
  {
    path: '/',
    component: () => import('@/layouts/MainLayout.vue'),
    redirect: '/usage',
    children: [
      {
        path: 'usage',
        name: 'usage',
        component: () => import('@/views/UsageView.vue'),
        meta: { title: '用量与日志', icon: 'DataAnalysis' },
      },
      {
        path: 'models',
        name: 'models',
        component: () => import('@/views/ModelsView.vue'),
        meta: { title: '模型接入', icon: 'Connection' },
      },
      {
        path: 'keys',
        name: 'keys',
        component: () => import('@/views/Keys.vue'),
        meta: { title: '密钥', icon: 'Key' },
      },
      {
        path: 'settings',
        name: 'settings',
        component: () => import('@/views/Settings.vue'),
        meta: { title: '系统设置', icon: 'Setting' },
      },
    ],
  },
  // 旧路径不再单独成页，统一兜底到 /usage（不做 redirect 映射表）；
  // 带上原路径供用量页提示「已从旧地址跳转」，query 键名固定为 from
  {
    path: '/:pathMatch(.*)*',
    name: 'not-found',
    redirect: (to) => ({ path: '/usage', query: { from: to.fullPath } }),
  },
]

const router = createRouter({
  history: createWebHistory(appBase()),
  routes,
})

// 导航进度：先于登录守卫登记，会话探测（bootstrap）耗时也能被进度条覆盖
router.beforeEach((to) => {
  beginNav(to.fullPath)
  return true
})

router.beforeEach(async (to) => {
  const auth = useAuthStore()
  // 首次导航先探测 HttpOnly Cookie 会话；已探测过则直接复用结果。
  await auth.bootstrap()
  if (!to.meta.public && !auth.loggedIn) {
    return { path: '/login', query: { redirect: to.fullPath } }
  }
  if (to.path === '/login' && auth.loggedIn) {
    return { path: '/usage' }
  }
  return true
})

// 导航结束：复位进度条。
// 页面标题：布局内页面由 MainLayout 结合页头上下文写入（含子页标题，更精确），
// 这里只为布局外的公开页（如 /login）兜底，避免两处互相覆盖。
// 滚动复位与 hash 定位统一由 MainLayout 负责（含标题聚焦），此处不再重复处理。
router.afterEach((to, _from, failure) => {
  // 被取消的旧导航只移除自己的目标，不会提前关掉仍在加载的新导航进度
  if (pendingTargets.has(to.fullPath) || !failure) endNav(to.fullPath)
  if (!to.meta.public) return
  const title = typeof to.meta.title === 'string' ? to.meta.title : ''
  document.title = title ? `${title} · NextAPI` : 'NextAPI'
})

// 发版后旧入口 chunk 已不存在：提示刷新，并做 10s 防抖避免循环刷新
const CHUNK_ERROR_RE = /dynamically imported module|Importing a module script failed|ChunkLoadError/i
const CHUNK_RELOAD_KEY = 'nextapi.chunk-reload'

router.onError((error) => {
  // 出错同样是导航结束：无论是否刷新都要复位进度条
  endNav()
  if (!CHUNK_ERROR_RE.test(String(error))) return
  const now = Date.now()
  let last = 0
  try {
    last = Number(sessionStorage.getItem(CHUNK_RELOAD_KEY) || 0)
  } catch {
    /* 隐私模式下无法读取，按首次处理 */
  }
  if (now - last > 10_000) {
    try {
      sessionStorage.setItem(CHUNK_RELOAD_KEY, String(now))
    } catch {
      /* 忽略 */
    }
    window.location.reload()
    return
  }
  ElMessage.error('页面资源加载失败，请刷新页面重试')
})

export default router
