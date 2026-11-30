// 模型接入二级导航的实时徽标：
// - routes：路由草稿中尚未保存的条数
// - pricing：未配置价格的模型数
// 面板通过 v-show 常驻，模块级 ref 让导航与面板共享状态。
import { ref } from 'vue'

const routeDirty = ref(0)
const unpriced = ref(0)

export function useModelBadges() {
  return { routeDirty, unpriced }
}
