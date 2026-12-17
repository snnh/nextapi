// 模型接入二级导航的实时徽标：
// - routes：路由草稿中尚未保存的条数
// - pricing：未配置价格的模型数
// - routeRevision：外部（上游弹窗移除/同步模型）改动线上路由后的失效信号
// 面板通过 v-show 常驻，模块级 ref 让导航与面板共享状态。
import { ref } from 'vue'

const routeDirty = ref(0)
const unpriced = ref(0)
const routeRevision = ref(0)

/** 上游弹窗等外部入口改动线上路由后通知模型路由面板重新拉取 */
export function bumpRouteRevision() {
  routeRevision.value++
}

export function useModelBadges() {
  return { routeDirty, unpriced, routeRevision }
}
