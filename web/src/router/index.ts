// 路由表（M8 契约冻结：路径与页面文件一一对应）+ 登录守卫
// M15 §6.4：history base 取部署前缀（<base href>），支持根路径与子路径反代
import { createRouter, createWebHistory, type RouteRecordRaw } from 'vue-router'
import { ElMessage } from 'element-plus'
import { useAuthStore } from '@/stores/auth'
import { appBase } from '@/utils/base'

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
  // M20：旧路径不再单独成页，统一兜底到 /usage（不做 redirect 映射表）
  { path: '/:pathMatch(.*)*', redirect: '/usage' },
]

const router = createRouter({
  history: createWebHistory(appBase()),
  routes,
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

// 页面标题跟随路由（浏览器历史与读屏都依赖它）
router.afterEach((to) => {
  const title = typeof to.meta.title === 'string' ? to.meta.title : ''
  document.title = title ? `${title} · NextAPI` : 'NextAPI'
  // 页面滚动容器是 MainLayout 的 #main；带 hash 的跳转由目标页面自行定位。
  if (!to.hash) {
    requestAnimationFrame(() => {
      document.getElementById('main')?.scrollTo({ top: 0 })
    })
  }
})

// 发版后旧入口 chunk 已不存在：提示刷新，并做 10s 防抖避免循环刷新
const CHUNK_ERROR_RE = /dynamically imported module|Importing a module script failed|ChunkLoadError/i
const CHUNK_RELOAD_KEY = 'nextapi.chunk-reload'

router.onError((error) => {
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
