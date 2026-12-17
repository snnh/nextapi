<template>
  <el-dialog
    v-model="visible"
    title="修改密码"
    class="dlg-sm"
    :close-on-click-modal="false"
    @closed="resetForm"
  >
    <p v-if="errorMsg" class="dialog-error" role="alert">{{ errorMsg }}</p>
    <el-form ref="formRef" :model="form" :rules="rules" label-width="90px" @submit.prevent>
      <el-form-item label="原密码" prop="old_password">
        <el-input
          v-model="form.old_password"
          aria-label="原密码"
          type="password"
          show-password
          autocomplete="current-password"
        />
      </el-form-item>
      <el-form-item label="新密码" prop="new_password">
        <el-input
          v-model="form.new_password"
          aria-label="新密码（至少 8 位）"
          type="password"
          show-password
          autocomplete="new-password"
          data-lpignore="true"
          data-1p-ignore
        />
        <div v-if="pwdStrength !== null" class="pwd-strength">
          <el-progress
            :percentage="pwdStrength.pct"
            :stroke-width="6"
            :color="pwdStrength.color"
            :show-text="false"
            class="pwd-bar"
            aria-hidden="true"
          />
          <!-- 强度文字变化需让读屏感知：作为 live region 播报 -->
          <span class="pwd-label" role="status" aria-live="polite">{{ pwdStrength.text }}</span>
        </div>
      </el-form-item>
      <el-form-item label="确认新密码" prop="confirm">
        <el-input
          v-model="form.confirm"
          aria-label="确认新密码"
          type="password"
          show-password
          autocomplete="new-password"
          data-lpignore="true"
          data-1p-ignore
        />
      </el-form-item>
    </el-form>
    <template #footer>
      <el-button @click="visible = false">取消</el-button>
      <el-button type="primary" :loading="saving" @click="submit">保存</el-button>
    </template>
  </el-dialog>
</template>

<script setup lang="ts">
import { computed, reactive, ref } from 'vue'
import { ElMessage, type FormInstance, type FormRules } from 'element-plus'
import { authApi } from '@/api'
import { errMsg } from '@/api/http'
import { useRouter } from 'vue-router'
import { useAuthStore } from '@/stores/auth'

const router = useRouter()
const auth = useAuthStore()
const visible = ref(false)
const saving = ref(false)
const errorMsg = ref('')
const formRef = ref<FormInstance>()

const form = reactive({ old_password: '', new_password: '', confirm: '' })

const rules: FormRules = {
  old_password: [{ required: true, message: '请输入原密码', trigger: 'blur' }],
  new_password: [
    { required: true, message: '请输入新密码', trigger: 'blur' },
    { min: 8, message: '新密码至少 8 位', trigger: 'blur' },
  ],
  confirm: [
    { required: true, message: '请再次输入新密码', trigger: 'blur' },
    {
      validator: (_r, v: string, cb) => {
        if (v !== form.new_password) cb(new Error('两次输入不一致'))
        else cb()
      },
      trigger: 'blur',
    },
  ],
}

type PwdStrength = { pct: number; color: string; text: string } | null

/** 新密码强度即时提示：弱=仅长度达标；中=含字母+数字；强=含大小写+数字+符号 */
const pwdStrength = computed<PwdStrength>(() => {
  const pw = form.new_password
  if (!pw) return null
  const hasLetter = /[a-zA-Z]/.test(pw)
  const hasDigit = /\d/.test(pw)
  const hasUpper = /[A-Z]/.test(pw)
  const hasLower = /[a-z]/.test(pw)
  const hasSymbol = /[^a-zA-Z0-9]/.test(pw)
  if (hasUpper && hasLower && hasDigit && hasSymbol) {
    return { pct: 100, color: 'var(--nx-success)', text: '强（含大小写字母、数字与符号）' }
  }
  if (hasLetter && hasDigit) {
    return { pct: 66, color: 'var(--nx-accent)', text: '中（含字母与数字）' }
  }
  if (pw.length >= 8) {
    return { pct: 33, color: 'var(--nx-warning)', text: '弱（仅长度达标，建议混入字母与数字）' }
  }
  return { pct: 0, color: 'var(--nx-danger)', text: '长度不足 8 位' }
})

function open() {
  form.old_password = ''
  form.new_password = ''
  form.confirm = ''
  errorMsg.value = ''
  visible.value = true
}

/** 关闭（含成功）后清空表单，防密码驻留内存 */
function resetForm() {
  form.old_password = ''
  form.new_password = ''
  form.confirm = ''
  errorMsg.value = ''
}

async function submit() {
  if (!formRef.value) return
  try {
    await formRef.value.validate()
  } catch {
    return
  }
  saving.value = true
  errorMsg.value = ''
  try {
    await authApi.changePassword({ old_password: form.old_password, new_password: form.new_password })
    ElMessage.success('密码已修改，请使用新密码重新登录')
    visible.value = false
    // 后端改密会递增 session_version 吊销旧 JWT；前端必须同步退出，避免下一次请求被 401 硬跳。
    auth.logout()
    router.push('/login')
  } catch (e) {
    errorMsg.value = errMsg(e)
  } finally {
    saving.value = false
  }
}

defineExpose({ open })
</script>

<style scoped>
.pwd-strength {
  width: 100%;
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
}
.pwd-bar {
  flex: 1;
  max-width: 160px;
}
.pwd-label {
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.dialog-error {
  margin: 0 0 var(--nx-space-3);
  padding: var(--nx-space-2) var(--nx-space-3);
  border: 1px solid var(--nx-danger-border);
  border-radius: var(--nx-radius);
  background: var(--nx-danger-soft);
  color: var(--nx-danger);
  font-size: var(--nx-font-small);
  line-height: 1.6;
}
</style>
