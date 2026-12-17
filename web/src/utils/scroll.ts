// ============================================================================
// 弹窗 / 抽屉内锚点定位
//
// 上游、价格规则等长表单弹窗都有「分区导航」按钮，定位逻辑必须一致：
// - 滚动容器是弹窗自身，滚动位置由 CSS `scroll-margin-top` 预留吸顶导航高度；
// - 目标分区若处于折叠状态，需先展开再滚动，否则只会滚到标题而内容仍收着。
// ============================================================================
import { nextTick } from 'vue'

export interface ScrollSectionOptions {
  /** 定位前执行（如展开目标所在的折叠分区）；存在时会等一帧让其内容渲染后再滚动 */
  before?: () => void
  behavior?: ScrollBehavior
}

/** 是否开启系统「减少动态效果」 */
export function prefersReducedMotion(): boolean {
  return (
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  )
}

/** JS 滚动行为：遵循 prefers-reduced-motion */
export function scrollBehavior(): ScrollBehavior {
  return prefersReducedMotion() ? 'auto' : 'smooth'
}

/** 平滑滚动到指定 id 的分区；元素不存在时静默忽略 */
export async function scrollToSection(id: string, opts: ScrollSectionOptions = {}): Promise<void> {
  opts.before?.()
  if (opts.before) await nextTick()
  document.getElementById(id)?.scrollIntoView({
    behavior: opts.behavior ?? scrollBehavior(),
    block: 'start',
  })
}
