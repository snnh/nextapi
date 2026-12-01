import { readonly, ref } from 'vue'

const MOBILE_MQ = '(max-width: 800px)'
const COMPACT_MQ = '(max-width: 1000px)'
const TABLET_MQ = '(max-width: 1400px)'
/** 密集表格断点：侧栏与二级导航占用后，1440–1750 常见笔记本的内容区不足以放全列 */
const TABLE_COMPACT_MQ = '(max-width: 1750px)'
/** 手机断点：设置页等需要严格区分手机/平板的页面使用 */
const PHONE_MQ = '(max-width: 599px)'
/** 宽屏断点：设置等双栏布局的下限；窄于此时走列表→详情，避免双栏挤成窄条 */
const WIDE_MQ = '(min-width: 1100px)'
/** 桌面断点：侧栏从图标栏切为完整侧栏 */
const DESKTOP_MQ = '(min-width: 1280px)'

/**
 * 全站断点（单一来源）：
 * - mobile  ≤800：卡片列表 / 单列筛选 / 抽屉导航
 * - compact ≤1000：平板窄区间，表格再隐藏低优先列
 * - tablet  ≤1400：紧凑表格列，隐藏次要列
 * - dense   ≤1750：密集表格（价格/代理/审计）在 1440–1750 笔记本上提前收列
 * - desktop >1400：完整列
 * - phone   <600：设置等页面走「列表 → 详情」
 * - wide    ≥1100：设置等页面走左右双栏
 * - nav     ≥1280：侧栏展开为完整导航
 * CSS 媒体查询与本文件的 800 / 1000 / 1400 保持一致；dense 仅用于列密度，不改变页面骨架。
 *
 * 模块加载时同步读取一次 matchMedia：首帧渲染前就拿到正确断点，
 * 避免移动端先按桌面布局渲染再跳变（抽屉/二级导航/分页三处同时抖动）。
 */
const isMobile = ref(false)
const isCompact = ref(false)
const isTablet = ref(false)
const isDense = ref(false)
const isPhone = ref(false)
const isWide = ref(false)
const isDesktop = ref(false)

const mobileRO = readonly(isMobile)
const compactRO = readonly(isCompact)
const tabletRO = readonly(isTablet)
const denseRO = readonly(isDense)
const phoneRO = readonly(isPhone)
const wideRO = readonly(isWide)
const desktopRO = readonly(isDesktop)

let initialized = false

function init() {
  if (initialized) return
  initialized = true
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return

  const mobileMq = window.matchMedia(MOBILE_MQ)
  const compactMq = window.matchMedia(COMPACT_MQ)
  const tabletMq = window.matchMedia(TABLET_MQ)
  const denseMq = window.matchMedia(TABLE_COMPACT_MQ)
  const phoneMq = window.matchMedia(PHONE_MQ)
  const wideMq = window.matchMedia(WIDE_MQ)
  const desktopMq = window.matchMedia(DESKTOP_MQ)

  const sync = () => {
    isMobile.value = mobileMq.matches
    isCompact.value = compactMq.matches
    isTablet.value = tabletMq.matches
    isDense.value = denseMq.matches
    isPhone.value = phoneMq.matches
    isWide.value = wideMq.matches
    isDesktop.value = desktopMq.matches
  }

  sync()
  for (const mq of [mobileMq, compactMq, tabletMq, denseMq, phoneMq, wideMq, desktopMq]) {
    if (typeof mq.addEventListener === 'function') mq.addEventListener('change', sync)
    else mq.addListener(sync)
  }
}

init()

export function useBreakpoint() {
  init()
  return {
    isMobile: mobileRO,
    isCompact: compactRO,
    isTablet: tabletRO,
    isDense: denseRO,
    isPhone: phoneRO,
    isWide: wideRO,
    isDesktop: desktopRO,
  }
}
