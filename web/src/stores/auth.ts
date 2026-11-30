// 登录态 store：token + username，localStorage 持久化
import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { authApi } from '@/api'
import { clearToken, getToken, setToken, USER_KEY } from '@/api/http'

export const useAuthStore = defineStore('auth', () => {
  const token = ref<string | null>(getToken())
  const username = ref<string | null>(localStorage.getItem(USER_KEY))
  const loggedIn = computed(() => !!token.value)

  async function login(user: string, pass: string, totpCode?: string) {
    if (import.meta.env.DEV && import.meta.env.VITE_UI_PREVIEW === 'true') {
      token.value = 'ui-preview-token'
      username.value = user || 'admin'
      setToken(token.value)
      localStorage.setItem(USER_KEY, username.value)
      return
    }
    const resp = await authApi.login({ username: user, password: pass, totp_code: totpCode || undefined })
    token.value = resp.token
    username.value = resp.username
    setToken(resp.token)
    localStorage.setItem(USER_KEY, resp.username)
  }

  function logout() {
    const oldToken = token.value
    token.value = null
    username.value = null
    clearToken()
    localStorage.removeItem(USER_KEY)
    // 服务端递增 session_version 吊销该 token（含其它标签页）。失败不阻塞本地退出：
    // 改密/TOTP 场景下 token 已被服务端吊销，这里只会得到 401。
    if (oldToken) void authApi.logout(oldToken).catch(() => {})
  }

  return { token, username, loggedIn, login, logout }
})
