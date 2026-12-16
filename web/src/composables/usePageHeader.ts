import { readonly, ref } from 'vue'

export interface PageHeader {
  /**
   * 当前子页标题（如「上游供应商」「运行参数」）。
   * - 手机端：顶栏直接显示它，替代模块名；
   * - 桌面端：作为模块名后的面包屑尾项（模块名 / 子页）。
   * 缺省时沿用路由 meta.title。
   */
  title?: string
  /**
   * 桌面端面包屑路径（如 ['模型接入', '上游供应商']）。
   * 与模块名重复的首项会被 MainLayout 自动省略，只保留子页部分。
   * 提供后优先于 title 用于面包屑。
   */
  breadcrumb?: string[]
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
 * 顶栏页头上下文：页面注册当前页名、面包屑、说明与返回动作，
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
