import { readonly, ref } from 'vue'

export interface PageHeader {
  /** 顶栏显示的当前页名；缺省时沿用路由 meta.title */
  title?: string
  /** 当前页说明；提供后顶栏标题旁显示问号 */
  help?: string
  /** 窄屏子页详情：顶栏返回上一级 */
  back?: {
    label: string
    action: () => void
  }
}

const state = ref<PageHeader | null>(null)

/**
 * 顶栏页头上下文：页面注册当前页名、说明与返回动作，
 * 由 MainLayout 统一渲染；页面卸载时清理，避免路由切换后残留。
 */
export function usePageHeader() {
  function setHeader(next: PageHeader) {
    state.value = next
  }

  function clearHeader() {
    state.value = null
  }

  return { header: readonly(state), setHeader, clearHeader }
}