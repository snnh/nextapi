import { createApp } from 'vue'
import { createPinia } from 'pinia'
import ElementPlus, { ElMessage } from 'element-plus'
import zhCn from 'element-plus/es/locale/lang/zh-cn'
import 'element-plus/dist/index.css'
import 'element-plus/theme-chalk/dark/css-vars.css'
import App from './App.vue'
import router from './router'
import { registerIcons } from './icons'
import { initTheme } from './composables/useTheme'
import { initDensity } from './composables/useDensity'
import './styles/index.css'
import './styles/theme.css'

initTheme()
initDensity()

const app = createApp(App)
app.use(createPinia())
app.use(router)
app.use(ElementPlus, { locale: zhCn })

// 应用级兜底：组件渲染/生命周期未捕获异常不再只剩白屏，至少给出可操作的提示
let lastUiErrorAt = 0
app.config.errorHandler = (err, _instance, info) => {
  console.error('[nextapi] 未捕获的前端异常', err, info)
  const now = Date.now()
  if (now - lastUiErrorAt < 3000) return
  lastUiErrorAt = now
  ElMessage.error('页面出现异常，请刷新页面重试')
}

// 全量注册会打爆入口 chunk；只注册模板/路由实际用到的图标。
registerIcons(app)

app.mount('#app')
