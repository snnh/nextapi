// axios 实例：Cookie 会话、401 处理、错误消息提取。
// 管理端 JWT 由后端写入 HttpOnly Cookie，前端不读取也不持久化 token；
// 页面代码禁止直接 import axios——一律走 api/index.ts 的分组函数。
import axios, { AxiosError } from 'axios'
import type { ApiErrorBody } from './types'
import { apiBase, appBase, appPath } from '@/utils/base'

/** 登录用户名持久化键（仅展示用，auth store 与 401 清理共用） */
export const USER_KEY = 'nextapi_user'

/** 提取后端统一错误体中的机器可读 code；无则 null。 */
export function errCode(e: unknown): string | null {
  if (axios.isAxiosError(e)) {
    return (e as AxiosError<ApiErrorBody>).response?.data?.error?.code ?? null
  }
  return null
}

/** 提取后端统一错误体 message；无则回退状态文案。响应带 x-request-id 时追加 request_id 便于与后端日志关联 */
export function errMsg(e: unknown): string {
  if (axios.isAxiosError(e)) {
    const ax = e as AxiosError<ApiErrorBody>
    let msg: string
    const bodyMsg = ax.response?.data?.error?.message
    if (bodyMsg) msg = bodyMsg
    else if (ax.code === 'ECONNABORTED') msg = '请求超时'
    else if (!ax.response) msg = '网络错误，无法连接服务器'
    else msg = `请求失败（HTTP ${ax.response.status}）`
    const requestId = ax.response?.headers?.['x-request-id']
    if (typeof requestId === 'string' && requestId) msg += `（request_id: ${requestId}）`
    return msg
  }
  return e instanceof Error ? e.message : String(e)
}

const http = axios.create({
  // 子路径部署：API 前缀随部署前缀变化，不再写死 /api
  baseURL: apiBase(),
  timeout: 30000,
  // HttpOnly Cookie 需要 withCredentials；自定义头同时作为 Cookie 认证的 CSRF 标记。
  withCredentials: true,
  headers: { 'X-Requested-With': 'XMLHttpRequest' },
  // 刻意不设全局 Content-Type：axios v1 一旦看到 application/json，就会把 FormData
  // 请求体交给 formDataToJSON 序列化（File 变 `{}`）——文件导入因此变成 JSON `{"file":{}}`，
  // 后端按 JSON 解析后报「参数错误: 请输入 url」。对象请求体由 axios 自动带
  // application/json，multipart 必须留空 Content-Type 让浏览器补 boundary。
})

http.interceptors.response.use(
  (resp) => resp,
  (error: AxiosError<ApiErrorBody>) => {
    const url = error.config?.url ?? ''
    // /auth/me 用于启动时探测 Cookie 会话，失败由路由守卫处理，不在这里整页跳转。
    if (
      error.response?.status === 401 &&
      !url.includes('/auth/login') &&
      !url.includes('/auth/me') &&
      !url.includes('/auth/logout')
    ) {
      localStorage.removeItem(USER_KEY)
      // 跳转登录时保留当前 path+search 作为 redirect（含部署前缀），登录成功后跳回
      const base = appBase()
      if (window.location.pathname !== appPath('login')) {
        // redirect 存「去掉部署前缀」的路径，登录成功后由 router.push 还原
        const rel = window.location.pathname.startsWith(base)
          ? window.location.pathname.slice(base.length)
          : window.location.pathname.replace(/^\//, '')
        const redirect = encodeURIComponent(`/${rel}${window.location.search}`)
        window.location.href = `${appPath('login')}?redirect=${redirect}`
      }
    }
    return Promise.reject(error)
  },
)

export default http
