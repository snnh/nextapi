<template>
  <div class="totp-panel">
    <el-alert type="info" :closable="false" class="tip">
      二次验证（TOTP）：启用后登录除密码外还需输入认证器（Google Authenticator / 1Password 等）的 6 位动态码。
      认证器丢失的恢复途径：在数据库执行
      <code>UPDATE admin_users SET totp_enabled = false, totp_secret_enc = NULL;</code>
    </el-alert>

    <div v-if="loading" v-loading="true" class="loading-box" aria-busy="true" aria-label="正在读取二次验证状态" />

    <!-- 加载失败：不落回「未启用」，避免误导用户以为二次验证没开 -->
    <ErrorState v-else-if="loadError" :message="`二次验证状态加载失败：${loadError}`" @retry="load" />

    <template v-else>
      <!-- 状态行 -->
      <div class="status-row">
        <el-tag effect="plain" size="small" :type="status?.enabled ? 'success' : 'info'">
          {{ status?.enabled ? '已启用' : status?.pending ? '待确认' : '未启用' }}
        </el-tag>
        <span class="status-text">
          {{ status?.enabled ? '登录已受二次验证保护' : status?.pending ? '机密已生成，请完成验证以启用' : '当前登录仅依赖密码' }}
        </span>
      </div>

      <!-- 未启用：设置流程 -->
      <template v-if="!status?.enabled">
        <template v-if="!setup">
          <el-form inline @submit.prevent>
            <el-form-item label="当前密码">
              <el-input
                class="w-200"
                v-model="setupPassword"
                aria-label="当前登录密码"
                type="password"
                show-password
                autocomplete="current-password"
                placeholder="设置 TOTP 需验证密码"
                />
            </el-form-item>
            <el-form-item>
              <el-button type="primary" :loading="busy" :disabled="!setupPassword" @click="doSetup">
                生成 TOTP 机密
              </el-button>
            </el-form-item>
          </el-form>
        </template>
        <div v-else class="setup-box card-subtle">
          <div class="qr-row">
            <img v-if="qrDataUrl" :src="qrDataUrl" class="qr" alt="TOTP 二维码" />
            <div class="secret-col">
              <div class="secret-label">无法扫码？手动输入机密：</div>
              <el-input :model-value="setup.secret" readonly aria-label="TOTP 密钥（手动输入用）" class="secret-input">
                <template #append>
                  <el-button aria-label="复制 TOTP 密钥" @click="copySecret">复制</el-button>
                </template>
              </el-input>
            </div>
          </div>
          <el-form inline @submit.prevent>
            <el-form-item label="验证码">
              <el-input
                class="w-180"
                v-model="enableCode"
                aria-label="认证器 6 位动态验证码"
                inputmode="numeric"
                placeholder="认证器 6 位数字"
                maxlength="6"
                @input="onEnableCodeInput"
                />
            </el-form-item>
            <el-form-item>
              <el-button type="primary" :loading="busy" :disabled="enableCode.length !== 6" @click="doEnable">
                验证并启用
              </el-button>
              <el-button :disabled="busy" @click="cancelSetup">取消</el-button>
            </el-form-item>
          </el-form>
        </div>
      </template>

      <!-- 已启用：禁用流程 -->
      <template v-else>
        <el-button v-if="!disabling" type="danger" plain @click="openDisable">禁用 TOTP</el-button>
        <el-form v-else inline @submit.prevent>
          <el-form-item label="密码">
            <el-input
              class="w-180"
              v-model="disableForm.password"
              aria-label="当前登录密码"
              type="password"
              show-password
              autocomplete="current-password"
              />
          </el-form-item>
          <el-form-item label="验证码">
            <el-input
              class="w-140"
              v-model="disableForm.code"
              aria-label="认证器 6 位动态验证码"
              inputmode="numeric"
              placeholder="6 位数字"
              maxlength="6"
              @input="onDisableCodeInput"
              />
          </el-form-item>
          <el-form-item>
            <el-button
              type="danger"
              :loading="busy"
              :disabled="!disableForm.password || disableForm.code.length !== 6"
              @click="doDisable"
            >
              确认禁用
            </el-button>
            <el-button :disabled="busy" @click="cancelDisable">取消</el-button>
          </el-form-item>
        </el-form>
      </template>
    </template>
  </div>
</template>

<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import { ElMessage } from 'element-plus'
import { useRouter } from 'vue-router'
import QRCode from 'qrcode'
import { authApi } from '@/api'
import ErrorState from '@/components/common/ErrorState.vue'
import { errMsg } from '@/api/http'
import { copyText } from '@/utils/clipboard'
import { useAuthStore } from '@/stores/auth'
import type { TotpSetupResp, TotpStatusResp } from '@/api/types'

const router = useRouter()
const auth = useAuthStore()

const loading = ref(false)
/** 加载失败原因：非空时渲染 ErrorState，避免把「读取失败」显示成「未启用」 */
const loadError = ref('')
const busy = ref(false)
const setupPassword = ref("")
const status = ref<TotpStatusResp | null>(null)
const setup = ref<TotpSetupResp | null>(null)
const qrDataUrl = ref('')
const enableCode = ref('')
const disabling = ref(false)
const disableForm = reactive({ password: '', code: '' })

async function load() {
  if (loading.value) return // 防连点
  loading.value = true
  loadError.value = ''
  try {
    status.value = await authApi.totpStatus()
  } catch (e) {
    loadError.value = errMsg(e)
    status.value = null
  } finally {
    loading.value = false
  }
}

/** 进入禁用流程：清空上一次的输入，避免残留验证码 */
function openDisable() {
  disableForm.password = ''
  disableForm.code = ''
  disabling.value = true
}

async function doSetup() {
  if (busy.value) return // 防重复点击
  busy.value = true
  try {
    setup.value = await authApi.totpSetup(setupPassword.value)
    setupPassword.value = ""
    qrDataUrl.value = await QRCode.toDataURL(setup.value.otpauth_url, { width: 180, margin: 1 })
    enableCode.value = ''
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    busy.value = false
  }
}

async function doEnable() {
  if (busy.value) return
  busy.value = true
  try {
    await authApi.totpEnable(enableCode.value)
    ElMessage.success('TOTP 已启用，所有会话已注销，请重新登录')
    relogin()
    return
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    busy.value = false
  }
}

async function doDisable() {
  if (busy.value) return
  busy.value = true
  try {
    await authApi.totpDisable(disableForm.password, disableForm.code)
    ElMessage.success('TOTP 已禁用，所有会话已注销，请重新登录')
    relogin()
    return
  } catch (e) {
    ElMessage.error(errMsg(e))
    disableForm.password = ''
  } finally {
    busy.value = false
  }
}

/**
 * enable/disable 成功后服务端已吊销全部会话：走 auth store 清登录态后回登录页。
 * （统一由 logout 清理 token/localStorage，避免直接操作 localStorage）
 */
function relogin() {
  auth.logout()
  router.push('/login')
}

/** 6 位验证码输入：仅保留数字 */
function digitsOnly(v: string): string {
  return v.replace(/\D/g, '')
}

function onEnableCodeInput(v: string) {
  enableCode.value = digitsOnly(v)
}

function onDisableCodeInput(v: string) {
  disableForm.code = digitsOnly(v)
}

function cancelSetup() {
  setup.value = null
  qrDataUrl.value = ''
  enableCode.value = ''
}

function cancelDisable() {
  disabling.value = false
  disableForm.password = ''
  disableForm.code = ''
}

function copySecret() {
  if (!setup.value) return
  void copyText(setup.value.secret, '已复制密钥')
}

onMounted(load)
</script>

<style scoped>
.totp-panel {
  max-width: 640px;
}
.tip {
  margin-bottom: var(--nx-space-4);
}
.tip code {
  padding: 1px var(--nx-space-1);
  border-radius: var(--nx-radius-sm);
  background: var(--nx-inset);
}
.loading-box {
  height: 120px;
}
.status-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--nx-space-2);
  margin-bottom: var(--nx-space-4);
}
.status-text {
  color: var(--nx-text-2);
  font-size: var(--nx-font-small);
}
/* 外框由全局 .card-subtle 提供（内层浅底卡，无阴影） */
.setup-box {
  min-width: 0;
}
.qr-row {
  display: flex;
  flex-wrap: wrap;
  gap: var(--nx-space-5);
  align-items: center;
  margin-bottom: var(--nx-space-4);
}
.qr {
  width: 180px;
  height: 180px;
  padding: var(--nx-space-1);
  border: 1px solid var(--nx-border);
  border-radius: var(--nx-radius-sm);
  /* 深色模式下二维码需要白色静区，避免与画布混在一起（设计系统豁免项） */
  background: #fff;
}
.secret-col {
  flex: 1;
  min-width: 240px;
}
.secret-label {
  margin-bottom: var(--nx-space-1);
  color: var(--nx-text-2);
  font-size: var(--nx-font-small);
}
.secret-input {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}
</style>
