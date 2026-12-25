<template>
  <div class="page login-page">
    <div class="login-theme"><ThemeToggle /></div>
    <el-card class="login-card" shadow="never">
      <div class="login-head">
        <AppLogo class="logo" :size="56" />
        <h1 class="title">NextAPI 管理后台</h1>
        <div class="subtitle">自托管 LLM 网关</div>
      </div>
      <p
        v-if="errorMsg"
        class="login-msg"
        :class="errorTone === 'error' ? 'is-error' : 'is-info'"
        :role="errorTone === 'error' ? 'alert' : 'status'"
      >
        {{ errorMsg }}
      </p>
      <el-form
        ref="formRef"
        :model="form"
        :rules="rules"
        size="large"
        label-position="top"
        @submit.prevent="handleLogin"
      >
        <el-form-item label="用户名" prop="username">
          <el-input
            ref="usernameInput"
            v-model="form.username"
            name="username"
            autocomplete="username"
            placeholder="用户名"
            :prefix-icon="User"
            clearable
          />
        </el-form-item>
        <el-form-item label="密码" prop="password">
          <el-input
            v-model="form.password"
            name="password"
            autocomplete="current-password"
            type="password"
            placeholder="密码"
            :prefix-icon="Lock"
            show-password
          />
        </el-form-item>
        <el-form-item v-if="needTotp" label="二次验证码" prop="totpCode">
          <el-input
            ref="totpInput"
            v-model="form.totpCode"
            name="one-time-code"
            autocomplete="one-time-code"
            inputmode="numeric"
            placeholder="认证器 6 位数字"
            :prefix-icon="Key"
            maxlength="6"
            clearable
          />
        </el-form-item>
        <el-form-item>
          <el-button class="login-btn" type="primary" native-type="submit" :loading="loading">登录</el-button>
        </el-form-item>
      </el-form>
    </el-card>
  </div>
</template>

<script setup lang="ts">
import { nextTick, onMounted, reactive, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import type { FormInstance, FormRules } from 'element-plus'
import { Key, Lock, User } from '@element-plus/icons-vue'
import { useAuthStore } from '@/stores/auth'
import { errCode, errMsg } from '@/api/http'
import { useBreakpoint } from '@/composables/useBreakpoint'
import ThemeToggle from '@/components/common/ThemeToggle.vue'
import AppLogo from '@/components/common/AppLogo.vue'

const router = useRouter()
const route = useRoute()
const auth = useAuthStore()
const { isMobile } = useBreakpoint()

const formRef = ref<FormInstance>()
const usernameInput = ref<{ focus: () => void } | null>(null)
const totpInput = ref<{ focus: () => void } | null>(null)
const loading = ref(false)
/** 后端返回 totp_required 后展示验证码输入框 */
const needTotp = ref(false)
const errorMsg = ref('')
/** 提示语义：info=引导（如「请输入验证码」），error=认证失败 */
const errorTone = ref<'info' | 'error'>('error')
const form = reactive({
  username: '',
  password: '',
  totpCode: '',
})

const rules: FormRules = {
  username: [{ required: true, message: '请输入用户名', trigger: 'blur' }],
  password: [{ required: true, message: '请输入密码', trigger: 'blur' }],
}

/**
 * 挂载后聚焦用户名：用 ref 聚焦替代 autofocus 属性。
 * 手机端不聚焦——自动弹出软键盘会把错误提示和「登录」按钮挤出可视区。
 */
onMounted(async () => {
  if (isMobile.value) return
  await nextTick()
  usernameInput.value?.focus()
})

/** 登录后跳转只允许站内绝对路径，防止 redirect 查询参数变成开放重定向。 */
function safeRedirect(raw: unknown): string {
  const s = typeof raw === 'string' ? raw : ''
  const lower = s.toLowerCase()
  if (
    !s.startsWith('/') ||
    s.startsWith('//') ||
    s.includes('\\') ||
    lower.startsWith('/%2f') ||
    lower.startsWith('/%5c') ||
    // %2e 可被浏览器归一为 ..，配合后续 // 变成协议相对地址。
    /%(2e|2f|5c)/i.test(s)
  )
    return '/usage'
  return s
}

async function handleLogin() {
  if (loading.value || !formRef.value) return
  try {
    await formRef.value.validate()
  } catch {
    return
  }
  errorMsg.value = ''
  errorTone.value = 'error'
  loading.value = true
  try {
    await auth.login(form.username, form.password, form.totpCode || undefined)
    router.push(safeRedirect(route.query.redirect))
  } catch (e) {
    const code = errCode(e)
    if (code === 'totp_required') {
      // 密码已通过，进入二次验证步骤（引导提示，不是失败）
      needTotp.value = true
      errorTone.value = 'info'
      errorMsg.value = '该账号已启用二次验证，请输入认证器验证码'
      await nextTick()
      totpInput.value?.focus()
    } else if (code === 'totp_invalid') {
      needTotp.value = true
      errorTone.value = 'error'
      form.totpCode = ''
      errorMsg.value = '验证码错误或已过期，请重新输入'
      await nextTick()
      totpInput.value?.focus()
    } else {
      // 普通失败（多为密码错误）：重置二次验证展示，避免残留误导
      needTotp.value = false
      errorTone.value = 'error'
      form.totpCode = ''
      errorMsg.value = errMsg(e)
    }
  } finally {
    loading.value = false
  }
}
</script>

<style scoped>
.login-page {
  position: relative;
  max-width: none;
  min-height: 100vh;
  min-height: 100dvh;
  padding: var(--nx-space-6);
  display: flex;
  align-items: center;
  justify-content: center;
  background:
    radial-gradient(ellipse at 50% -10%, var(--nx-accent-soft), transparent 58%),
    var(--nx-canvas);
}

.login-theme {
  position: absolute;
  top: var(--nx-space-4);
  right: var(--nx-space-4);
}

/* 卡片走全局卡片口径：16px 圆角 + 1px 边界 + 极轻投影 */
.login-card {
  width: 400px;
  max-width: 100%;
  border-radius: var(--nx-card-radius);
  border: 1px solid var(--nx-card-border);
  background: var(--nx-card-bg);
  box-shadow: var(--nx-card-shadow);
}
.login-card :deep(.el-card__body) {
  padding: var(--nx-space-6) var(--nx-space-5) var(--nx-space-5);
}

.login-head {
  text-align: center;
  margin-bottom: var(--nx-space-6);
}

.logo {
  display: block;
  margin: 0 auto;
}

.title {
  margin: var(--nx-space-3) 0 var(--nx-space-1);
  font-size: var(--nx-font-lg);
  font-weight: 600;
  letter-spacing: 0.01em;
  color: var(--nx-text);
}

.subtitle {
  font-size: var(--nx-font-small);
  color: var(--nx-text-3);
}

/* 提示条：引导信息用 info，认证失败用 danger；只共用排版 */
.login-msg {
  margin: 0 0 var(--nx-space-4);
  padding: var(--nx-space-2) var(--nx-space-3);
  border: 1px solid transparent;
  border-radius: var(--nx-radius);
  font-size: var(--nx-font-small);
  line-height: 1.6;
}
.login-msg.is-info {
  border-color: var(--nx-info-border);
  background: var(--nx-info-soft);
  color: var(--nx-info);
}
.login-msg.is-error {
  border-color: var(--nx-danger-border);
  background: var(--nx-danger-soft);
  color: var(--nx-danger);
}

.login-card :deep(.el-form-item) {
  margin-bottom: var(--nx-space-4);
}
.login-card :deep(.el-form-item__label) {
  padding-bottom: var(--nx-space-1);
  color: var(--nx-text-2);
  font-size: var(--nx-font-caption);
}

.login-btn {
  width: 100%;
  min-height: var(--nx-touch);
  margin-top: var(--nx-space-1);
}

@media (max-width: 599px) {
  /* 手机：内容顶部对齐，软键盘弹出时不会把表单居中裁掉 */
  .login-page {
    /* 顶部留出主题切换按钮高度，避免按钮压住卡片右上角 */
    padding: calc(var(--nx-touch) + var(--nx-space-4)) var(--nx-page-pad) var(--nx-page-pad);
    align-items: flex-start;
  }
  .login-theme {
    top: var(--nx-space-2);
    right: var(--nx-space-2);
  }
  .login-card :deep(.el-card__body) {
    padding: var(--nx-space-5) var(--nx-space-4) var(--nx-space-4);
  }
  .login-head {
    margin-bottom: var(--nx-space-5);
  }
}
</style>
