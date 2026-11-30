// 登录态 store：用户名仅用于展示；会话 JWT 由后端写 HttpOnly Cookie，前端不可读。
import { defineStore } from 'pinia'
import { ref } from 'vue'
import { authApi } from '@/api'
import { USER_KEY } from '@/api/http'

const UI_PREVIEW = import.meta.env.DEV && import.meta.env.VITE_UI_PREVIEW === 'true'

export const useAuthStore = defineStore('auth', () => {
  const username = ref<string | null>(null)
  const loggedIn = ref(false)
  /** 启动/路由切换只探测一次 /me，避免每个页面都打后端。 */
  let bootstrapPromise: Promise<boolean> | null = null

  async function bootstrap(): Promise<boolean> {
    // 旧版本把 token 存在 localStorage；升级后立即清除，避免历史凭据残留。
    try {
      localStorage.removeItem('nextapi_token')
    } catch {
      /* 隐私模式下不可用 */
    }
    if (UI_PREVIEW) {
      username.value = localStorage.getItem(USER_KEY) || 'admin'
      loggedIn.value = true
      return true
    }
    if (bootstrapPromise) return bootstrapPromise
    bootstrapPromise = (async () => {
      try {
        const me = await authApi.me()
        username.value = me.username
        loggedIn.value = true
        localStorage.setItem(USER_KEY, me.username)
        return true
      } catch {
        username.value = null
        loggedIn.value = false
        localStorage.removeItem(USER_KEY)
        return false
      }
    })()
    return bootstrapPromise
  }

  async function login(user: string, pass: string, totpCode?: string) {
    if (UI_PREVIEW) {
      username.value = user || 'admin'
      loggedIn.value = true
      localStorage.setItem(USER_KEY, username.value)
      bootstrapPromise = Promise.resolve(true)
      return
    }
    const resp = await authApi.login({
      username: user,
      password: pass,
      totp_code: totpCode || undefined,
    })
    username.value = resp.username
    loggedIn.value = true
    localStorage.setItem(USER_KEY, resp.username)
    bootstrapPromise = Promise.resolve(true)
  }

  function logout() {
    loggedIn.value = false
    username.value = null
    localStorage.removeItem(USER_KEY)
    bootstrapPromise = Promise.resolve(false)
    // Cookie 由后端清除；失败也不阻塞本地退出（改密/TOTP 场景下会话已失效）。
    void authApi.logout().catch(() => {})
  }

  return { username, loggedIn, bootstrap, login, logout }
})
