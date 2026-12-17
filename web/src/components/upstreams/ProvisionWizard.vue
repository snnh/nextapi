<template>
  <el-dialog
    v-model="visible"
    title="接入上游向导"
    class="dlg"
    :close-on-click-modal="false"
    :before-close="beforeWizardClose"
    destroy-on-close
    @closed="reset"
  >
    <el-steps :active="step" align-center finish-status="success" class="steps">
      <el-step title="选择供应商">
        <template #title>
          <button
            v-if="step > 0 && !hasProvisioned"
            type="button"
            class="step-link"
            @click="goStep(0)"
          >
            选择供应商
          </button>
          <span v-else>选择供应商</span>
        </template>
      </el-step>
      <el-step title="填写凭证">
        <template #title>
          <button v-if="step === 2" type="button" class="step-link" @click="goStep(1)">
            填写凭证
          </button>
          <span v-else>填写凭证</span>
        </template>
      </el-step>
      <el-step title="连通与模型" />
    </el-steps>

    <!-- 1. 选择供应商 -->
    <div v-if="step === 0" class="step-body">
      <el-input
        v-model="keyword"
        placeholder="搜索供应商名称 / 类型"
        clearable
        :prefix-icon="Search"
        class="mb-3"
      />
      <div class="preset-list">
        <div
          v-for="p in filteredPresets"
          :key="p.name"
          class="preset-item"
          :class="{ active: picked?.name === p.name }"
          role="button"
          tabindex="0"
          :aria-pressed="picked?.name === p.name"
          @click="pick(p)"
          @keyup.enter="pick(p)"
          @keyup.space.prevent="pick(p)"
        >
          <div class="preset-head">
            <span class="preset-name">{{ p.display_name }}</span>
            <el-tag effect="plain" size="small" type="info">{{ p.kind }}</el-tag>
            <el-tag v-if="p.auth_kind === 'oauth'" size="small" type="warning" effect="plain">
              OAuth 授权
            </el-tag>
            <el-icon v-if="picked?.name === p.name" class="check"><CircleCheckFilled /></el-icon>
          </div>
          <div class="hint">{{ p.description }}</div>
          <div class="tag-group">
            <el-tag
              v-for="proto in p.protocols"
              :key="proto"
              size="small"
              type="primary"
              effect="plain"
            >
              {{ PROTOCOL_LABEL(proto) }}
            </el-tag>
          </div>
        </div>
        <EmptyState v-if="!filteredPresets.length" title="没有匹配的供应商预设" description="换个关键词试试，或返回后手动配置上游。" />
      </div>
    </div>

    <!-- 2. 填写凭证 -->
    <el-form v-else-if="step === 1" label-width="100px" class="step-body" @submit.prevent>
      <el-alert
        v-if="hasProvisioned"
        type="info"
        :closable="false"
        show-icon
        class="re-edit-hint"
        title="上游已创建：可修改名称或凭证后重新测试；域名与供应商需重新接入才能更换。"
      />
      <el-form-item label="供应商">
        <div class="hint">
          {{ picked?.display_name }}（{{ picked?.kind }}）
        </div>
      </el-form-item>
      <el-form-item label="上游名称" required>
        <el-input v-model="name" placeholder="用于区分同一供应商的多个账号" clearable />
      </el-form-item>
      <!-- OAuth 渠道（Devin）：免 API Key，用 Devin 账号授权换取会话凭证 -->
      <el-form-item v-if="isOauth" label="Devin 授权">
        <div class="api-key-block">
          <div class="hint">
            点击「开始授权」登录 Devin，把页面给出的授权码粘贴回来兑换。凭证会随上游一起加密保存；
            也可以先创建上游，之后在列表中补授权。
          </div>
          <div class="oauth-state">
            <el-button size="small" :loading="devinAuthLoading" @click="devinStartAuth">
              开始授权
            </el-button>
            <el-input
              v-model="devinCode"
              size="small"
              class="devin-code"
              placeholder="粘贴授权码（code）"
              clearable
            />
            <el-button
              size="small"
              type="primary"
              :loading="devinExchangeLoading"
              :disabled="!devinCode.trim()"
              @click="devinExchange"
            >
              兑换凭证
            </el-button>
            <el-tag v-if="apiKey.trim()" size="small" type="success" effect="plain">
              已获取 session token
            </el-tag>
          </div>
        </div>
      </el-form-item>
      <el-form-item v-else label="API Key" required>
        <el-input
          v-model="apiKey"
          type="password"
          show-password
          autocomplete="new-password"
          data-lpignore="true"
          data-1p-ignore
          placeholder="必填；加密保存，之后需二次验证才能查看"
          clearable
        />
      </el-form-item>
      <el-form-item v-if="domainChoices.length > 1" label="接入域名">
        <el-radio-group v-model="domainMode" :disabled="hasProvisioned">
          <el-radio-button v-for="d in domainChoices" :key="d.value" :value="d.value">
            {{ d.label }}
          </el-radio-button>
        </el-radio-group>
      </el-form-item>
      <template v-if="useWorkspace">
        <el-form-item label="Workspace ID" required>
          <el-input
            v-model="workspaceId"
            :disabled="hasProvisioned"
            placeholder="如 llm-xxxxxx（控制台「业务空间详情」或 API Key 弹窗的 API Host）"
            autocomplete="off"
            clearable
          />
        </el-form-item>
        <el-form-item label="地域" required>
          <el-select class="w-full" v-model="region" :disabled="hasProvisioned">
            <el-option
              v-for="r in workspaceDomain?.regions ?? []"
              :key="r.id"
              :label="`${r.name}（${r.id}）`"
              :value="r.id"
            />
          </el-select>
        </el-form-item>
      </template>
      <el-form-item label="Base URL">
        <el-input :model-value="baseUrlPreview" readonly />
      </el-form-item>
      <el-form-item
        v-for="(url, proto) in protocolBaseUrlPreviews"
        :key="proto"
        :label="`${PROTOCOL_LABEL(String(proto))} 地址`"
      >
        <el-input :model-value="String(url)" readonly />
      </el-form-item>
      <el-form-item v-if="mediaBaseUrlPreview" label="媒体地址（图像原生）">
        <el-input :model-value="mediaBaseUrlPreview" readonly />
      </el-form-item>
      <div v-if="domainHint" class="hint domain-hint">{{ domainHint }}</div>
      <div v-if="conflict" class="hint conflict">
        名称「{{ name }}」已存在，请修改名称后重试。
      </div>
    </el-form>

    <!-- 3. 连通与模型 -->
    <div v-else class="step-body">
      <el-alert
        v-if="result?.test.ok"
        type="success"
        :closable="false"
        show-icon
        :title="`连通正常 HTTP ${result.test.status} · ${result.test.latency_ms}ms`"
      >
        <div v-if="isOauth" class="hint">{{ devinAccountHint }}</div>
      </el-alert>
      <el-alert
        v-else
        type="error"
        :closable="false"
        show-icon
        :title="result?.test.error || '连通测试失败'"
      >
        <div class="hint">
          {{
            isOauth && !apiKey.trim()
              ? '上游已创建，但尚未绑定凭证。返回填写凭证完成 Devin 授权后再测试。'
              : '上游已创建，可返回修改凭证后重试，或稍后到列表页处理。'
          }}
        </div>
        <div class="test-actions">
          <el-button size="small" :loading="testing" @click="retryTest">重试连通测试</el-button>
          <el-button size="small" @click="goStep(1)">返回修改凭证</el-button>
        </div>
      </el-alert>

      <div v-if="isOauth && !apiKey.trim()" class="hint">
        未授权时该上游不会参与路由。请先完成 Devin 授权，再拉取模型并建立路由。
      </div>

      <div v-if="!isOauth || apiKey.trim()" class="group-title">模型发现</div>
      <div v-if="isOauth && !apiKey.trim()" />
      <div v-else-if="modelsLoading" class="hint">正在拉取模型列表…</div>
      <el-alert
        v-else-if="modelsErr"
        type="warning"
        :closable="false"
        show-icon
        :title="`拉取模型失败：${modelsErr}`"
      >
        <el-button size="small" :icon="Refresh" class="mt-2" @click="fetchModels">
          重试拉取
        </el-button>
      </el-alert>
      <template v-else>
        <div class="hint">
          发现 <b>{{ models.length }}</b> 个模型，其中 <b>{{ newCount }}</b> 个尚未建立路由。
        </div>
        <div class="sync-actions">
          <template v-if="modelSync === 'auto'">
            <div class="hint">
              该上游为「自动同步」：托管路由会跟随上游模型列表增删。
            </div>
            <el-button
              type="primary"
              size="small"
              :loading="syncRunning"
              @click="runSync"
            >
              立即同步模型
            </el-button>
          </template>
          <template v-else>
            <div class="hint">
              该上游为「手动同步」：需要逐个选择模型时，可到上游编辑页拉取；也可以在这里一次为所有新模型创建路由。
            </div>
            <el-button
              type="primary"
              size="small"
              :loading="syncRunning"
              :disabled="newCount === 0"
              @click="createAllRoutes"
            >
              为 {{ newCount }} 个新模型创建路由
            </el-button>
          </template>
        </div>
        <el-alert
          v-if="syncReport"
          type="success"
          :closable="false"
          show-icon
          class="report"
          :title="`同步完成：新增 ${syncReport.added.length} · 移除 ${syncReport.removed.length} · 保留 ${syncReport.kept}`"
        />
      </template>
    </div>

    <template #footer>
      <template v-if="step === 0">
        <el-button @click="cancelWizard">取消</el-button>
        <el-button type="primary" :disabled="!picked" @click="step = 1">下一步</el-button>
      </template>
      <template v-else-if="step === 1">
        <el-button v-if="!hasProvisioned" @click="step = 0">上一步</el-button>
        <el-button v-else @click="step = 2">返回结果</el-button>
        <el-button type="primary" :loading="submitting" @click="submit">
          {{ hasProvisioned ? '保存并重新测试' : '接入并测试' }}
        </el-button>
      </template>
      <template v-else>
        <el-button @click="finish">完成</el-button>
        <el-button type="primary" @click="gotoRoutes">下一步：配置模型路由</el-button>
      </template>
    </template>
  </el-dialog>
</template>

<script setup lang="ts">
import { isSafeExternalUrl } from '@/utils/base'
import EmptyState from '@/components/common/EmptyState.vue'
import { computed, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import { CircleCheckFilled, Refresh, Search } from '@element-plus/icons-vue'
import { presetApi, upstreamApi } from '@/api'
import { errMsg } from '@/api/http'
import { PROTOCOL_LABEL } from '@/utils/consts'
import { useDirtyGuard } from '@/composables/useDirtyGuard'
import type {
  ModelSyncReport,
  Preset,
  ProvisionReq,
  ProvisionResp,
  UpstreamModelItem,
} from '@/api/types'

const props = defineProps<{
  modelValue: boolean
  presets: Preset[]
  /** 从预设卡片直接进入时预选的供应商 */
  initialPreset?: Preset | null
}>()

const emit = defineEmits<{
  'update:modelValue': [boolean]
  /** 上游已创建/同步完成，父级刷新列表 */
  saved: []
  'goto-routes': []
}>()

const visible = computed({
  get: () => props.modelValue,
  set: (v: boolean) => emit('update:modelValue', v),
})

// —— 步骤状态 ——
const step = ref(0)
const keyword = ref('')
const picked = ref<Preset | null>(null)

// —— 凭证 ——
const name = ref('')
const apiKey = ref('')
const submitting = ref(false)
/** 进入凭证步骤后才有未保存内容，关闭前提示（避免已填 Key 静默丢失） */
const dirty = useDirtyGuard(() => ({
  step: step.value,
  preset: picked.value?.name ?? '',
  name: name.value,
  apiKey: apiKey.value,
  domainMode: domainMode.value,
  workspaceId: workspaceId.value,
  region: region.value,
}))

watch(step, (v) => {
  if (v === 1) dirty.snapshot()
})
const conflict = ref(false)
const result = ref<ProvisionResp | null>(null)
/** 上游已创建（step 2 之前已成功 provision）：再次回到凭证步骤时走更新而非新建 */
const hasProvisioned = computed(() => !!result.value?.upstream?.id)
const testing = ref(false)

// —— 接入域名（共享 / 统一域名 / 业务空间专属域名；预设未声明时不展示选择器）——
type DomainMode = 'shared' | 'unified' | 'workspace'
const domainMode = ref<DomainMode>('shared')
const workspaceId = ref('')
const region = ref('')

const workspaceDomain = computed(() => picked.value?.workspace_domain ?? null)
const unifiedDomain = computed(() => picked.value?.unified_domain ?? null)
const useWorkspace = computed(() => !!workspaceDomain.value && domainMode.value === 'workspace')

/** 域名选项：共享域名恒有；统一域名 / 业务空间专属域名按预设声明追加 */
const domainChoices = computed<{ value: DomainMode; label: string }[]>(() => {
  const out: { value: DomainMode; label: string }[] = [{ value: 'shared', label: '共享域名' }]
  if (unifiedDomain.value) {
    out.push({ value: 'unified', label: `${unifiedDomain.value.label}（推荐）` })
  }
  if (workspaceDomain.value) {
    out.push({ value: 'workspace', label: '业务空间专属域名' })
  }
  return out
})

const domainHint = computed(() => {
  if (useWorkspace.value) return workspaceDomain.value?.hint ?? ''
  if (domainMode.value === 'unified') return unifiedDomain.value?.hint ?? ''
  if (domainChoices.value.length > 1) {
    return '百炼共享域名（dashscope.aliyuncs.com）自 2026-09-30 起不再迭代新特性，建议改用上方的统一域名或业务空间专属域名。'
  }
  return ''
})

/** 模板渲染：替换 {workspaceId} / {region} 占位符（与后端 render_domain 一致） */
function renderTpl(tpl: string): string {
  return tpl.split('{workspaceId}').join(workspaceId.value.trim()).split('{region}').join(region.value)
}

/** 选择预设/打开时重置域名状态；有专属域名模板时默认选第一个地域 */
function initDomain(p: Preset | null) {
  domainMode.value = 'shared'
  workspaceId.value = ''
  region.value = p?.workspace_domain?.regions[0]?.id ?? ''
}

/** 当前模式的目标地址（shared 返回 null = 用预设默认；统一域名静态；专属域名渲染占位符） */
const activeDomain = computed<{
  base_url: string
  media_base_url: string | null
  protocol_base_urls: Record<string, string>
} | null>(() => {
  if (domainMode.value === 'unified' && unifiedDomain.value) {
    const u = unifiedDomain.value
    return {
      base_url: u.base_url,
      media_base_url: u.media_base_url,
      protocol_base_urls: u.protocol_base_urls,
    }
  }
  if (useWorkspace.value && workspaceDomain.value) {
    const w = workspaceDomain.value
    const roots: Record<string, string> = {}
    for (const [proto, tpl] of Object.entries(w.protocol_base_urls)) {
      roots[proto] = renderTpl(tpl)
    }
    return {
      base_url: renderTpl(w.base_url),
      media_base_url: w.media_base_url ? renderTpl(w.media_base_url) : null,
      protocol_base_urls: roots,
    }
  }
  return null
})

const baseUrlPreview = computed(() => {
  const p = picked.value
  if (!p) return ''
  return activeDomain.value?.base_url ?? p.base_url
})

const protocolBaseUrlPreviews = computed<Record<string, string>>(() => {
  const p = picked.value
  if (!p) return {}
  const out: Record<string, string> = { ...(p.protocol_base_urls ?? {}) }
  for (const [proto, url] of Object.entries(activeDomain.value?.protocol_base_urls ?? {})) {
    out[proto] = url
  }
  return out
})

const mediaBaseUrlPreview = computed(() => {
  const p = picked.value
  if (!p) return ''
  if (activeDomain.value) return activeDomain.value.media_base_url ?? ''
  return p.media_base_url ?? ''
})

// —— OAuth 渠道（Devin）：CLI PKCE 无头授权（verifier 仅暂存内存，兑换后即弃）——
/** Devin 探测结果摘要（账号 / 套餐 / 可用模型数：Free 计划多模型被门控，只列可用数） */
const devinAccountHint = computed(() => {
  const t = result.value?.test
  if (!t?.ok) return ''
  const parts: string[] = []
  if (t.email) parts.push(`账号 ${t.email}`)
  if (t.plan) parts.push(`套餐 ${t.plan}`)
  if (typeof t.models === 'number') parts.push(`可用模型 ${t.models} 个`)
  return parts.join(' · ')
})

const isOauth = computed(() => picked.value?.auth_kind === 'oauth')
const devinPkce = ref<{ state: string; code_verifier: string } | null>(null)
const devinCode = ref('')
const devinAuthLoading = ref(false)
const devinExchangeLoading = ref(false)

/** 第一步：生成 PKCE 会话并在新窗口打开 Devin 授权页 */
async function devinStartAuth() {
  devinAuthLoading.value = true
  try {
    const r = await upstreamApi.devinPkceStart()
    devinPkce.value = { state: r.state, code_verifier: r.code_verifier }
    if (!isSafeExternalUrl(r.authorize_url)) {
      ElMessage.error('授权地址非法（仅允许 HTTPS）')
      return
    }
    window.open(r.authorize_url, '_blank', 'noopener,noreferrer')
    ElMessage.info('已在新窗口打开 Devin 授权页；完成授权后把页面给出的授权码粘贴回来兑换')
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    devinAuthLoading.value = false
  }
}

/** 第二步：授权码 + verifier 兑换 session token（随渠道一起加密保存） */
async function devinExchange() {
  if (!devinPkce.value) {
    ElMessage.warning('请先点击「开始授权」')
    return
  }
  const code = devinCode.value.trim()
  if (!code) return
  devinExchangeLoading.value = true
  try {
    const r = await upstreamApi.devinPkceExchange({
      code,
      code_verifier: devinPkce.value.code_verifier,
      base_url: picked.value?.base_url || undefined,
    })
    apiKey.value = r.token
    devinCode.value = ''
    devinPkce.value = null
    ElMessage.success('兑换成功，session token 已就绪（接入后加密存储）')
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    devinExchangeLoading.value = false
  }
}

// —— 模型发现与同步 ——
const modelsLoading = ref(false)
const modelsErr = ref('')
const models = ref<UpstreamModelItem[]>([])
const modelSync = ref<'manual' | 'auto'>('manual')
const syncRunning = ref(false)
const syncReport = ref<ModelSyncReport | null>(null)

const filteredPresets = computed(() => {
  const kw = keyword.value.trim().toLowerCase()
  if (!kw) return props.presets
  return props.presets.filter(
    (p) =>
      p.display_name.toLowerCase().includes(kw) ||
      p.name.toLowerCase().includes(kw) ||
      p.kind.toLowerCase().includes(kw),
  )
})

const newCount = computed(() => models.value.filter((m) => m.status === 'new').length)

const upstreamId = computed(() => result.value?.upstream?.id ?? '')

watch(
  () => props.modelValue,
  (v) => {
    if (!v) return
    // 打开时：带预选则直接进入凭证步骤，否则从选择供应商开始
    const p = props.initialPreset ?? null
    picked.value = p
    step.value = p ? 1 : 0
    name.value = p?.name ?? ''
    apiKey.value = ''
    conflict.value = false
    result.value = null
    models.value = []
    modelsErr.value = ''
    syncReport.value = null
    devinPkce.value = null
    devinCode.value = ''
    initDomain(p)
  },
)

function pick(p: Preset) {
  picked.value = p
  initDomain(p)
  if (!name.value.trim()) name.value = p.name
}

function beforeWizardClose(done: () => void) {
  dirty.confirmClose(done)
}

function cancelWizard() {
  void dirty.confirmThen(() => {
    visible.value = false
  })
}

function reset() {
  step.value = 0
  keyword.value = ''
  picked.value = null
  name.value = ''
  apiKey.value = ''
  submitting.value = false
  testing.value = false
  conflict.value = false
  result.value = null
  models.value = []
  modelsErr.value = ''
  syncRunning.value = false
  syncReport.value = null
  devinPkce.value = null
  devinCode.value = ''
  initDomain(null)
}

/** 步骤条回退：只允许回到已完成的步骤；已创建上游后不能回到选择供应商 */
function goStep(target: number) {
  if (target >= step.value) return
  if (target === 0 && hasProvisioned.value) return
  step.value = target
}

/** 重试连通测试（上游已存在）：成功后刷新模型列表 */
async function retryTest() {
  if (!upstreamId.value || testing.value) return
  testing.value = true
  try {
    const test = await upstreamApi.test(upstreamId.value)
    if (result.value) result.value = { ...result.value, test }
    if (test.ok) {
      ElMessage.success('连通测试通过')
      if ((!isOauth.value || apiKey.value.trim()) && (!models.value.length || modelsErr.value)) {
        await fetchModels()
      }
    } else {
      ElMessage.warning('连通测试未通过')
    }
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    testing.value = false
  }
}

/** 接入：创建上游 + 自动连通测试，成功后自动进入模型发现 */
async function submit() {
  if (!picked.value || submitting.value) return
  if (!name.value.trim()) {
    ElMessage.warning('请输入上游名称')
    return
  }
  if (!isOauth.value && !apiKey.value.trim()) {
    ElMessage.warning('请填写 API Key')
    return
  }
  const wsId = workspaceId.value.trim()
  if (domainMode.value === 'workspace') {
    // 与后端 validate_workspace_id 同口径（1-63、首尾非连字符、仅字母数字连字符）
    if (!/^[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?$/.test(wsId)) {
      ElMessage.warning('Workspace ID 非法：仅字母、数字与连字符，长度 1-63，首尾不能是连字符')
      return
    }
    if (!region.value) {
      ElMessage.warning('请选择业务空间所在地域')
      return
    }
  }
  submitting.value = true
  conflict.value = false
  // 已创建过上游：只更新名称/凭证并重新测试，避免重复创建
  if (hasProvisioned.value) {
    try {
      await upstreamApi.update(upstreamId.value, {
        name: name.value.trim(),
        ...(apiKey.value.trim() ? { api_key: apiKey.value.trim() } : {}),
      })
      const test = await upstreamApi.test(upstreamId.value)
      if (result.value) result.value = { ...result.value, test }
      dirty.disarm()
      emit('saved')
      if (test.ok) {
        ElMessage.success('已更新并测试通过')
        if ((!isOauth.value || apiKey.value.trim()) && (!models.value.length || modelsErr.value)) {
          await fetchModels()
        }
      } else {
        ElMessage.warning('已更新，但连通测试未通过')
      }
      step.value = 2
    } catch (e) {
      const msg = errMsg(e)
      if (msg.includes('已存在')) {
        conflict.value = true
        ElMessage.warning('名称已存在，请修改名称后重试')
      } else {
        ElMessage.error(msg)
      }
    } finally {
      submitting.value = false
    }
    return
  }
  try {
    const body: ProvisionReq = {
      api_key: apiKey.value.trim(),
      name: name.value.trim(),
    }
    if (domainChoices.value.length > 1) {
      body.domain = domainMode.value
    }
    if (domainMode.value === 'workspace') {
      body.workspace_id = wsId
      body.region = region.value
    }
    const resp = await presetApi.provision(picked.value.name, body)
    result.value = resp
    step.value = 2
    dirty.disarm()
    emit('saved')
    if (resp.test.ok) ElMessage.success('上游已接入，连通正常')
    else ElMessage.warning('上游已创建，但连通测试未通过')
    // OAuth 渠道未授权时不拉模型列表（避免必然失败），待授权后到上游页拉取
    if (!isOauth.value || apiKey.value.trim()) fetchModels()
  } catch (e) {
    const msg = errMsg(e)
    if (msg.includes('已存在')) {
      conflict.value = true
      ElMessage.warning('名称已存在，请修改名称后重试')
    } else {
      ElMessage.error(msg)
    }
  } finally {
    submitting.value = false
  }
}

/** 拉取上游模型列表（用于展示发现数量与新增路由） */
async function fetchModels() {
  if (!upstreamId.value) return
  modelsLoading.value = true
  modelsErr.value = ''
  try {
    const r = await upstreamApi.fetchModels(upstreamId.value)
    models.value = r.items
    modelSync.value = r.model_sync
  } catch (e) {
    modelsErr.value = errMsg(e)
  } finally {
    modelsLoading.value = false
  }
}

/** 自动同步渠道：立即全量对账托管路由 */
async function runSync() {
  if (!upstreamId.value || syncRunning.value) return
  syncRunning.value = true
  try {
    syncReport.value = await upstreamApi.syncModels(upstreamId.value)
    ElMessage.success('同步完成')
    emit('saved')
    await fetchModels()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    syncRunning.value = false
  }
}

/** 手动同步渠道：为全部未路由模型创建手动路由 */
async function createAllRoutes() {
  if (!upstreamId.value || syncRunning.value) return
  const names = models.value.filter((m) => m.status === 'new').map((m) => m.name)
  if (!names.length) return
  syncRunning.value = true
  try {
    syncReport.value = await upstreamApi.addModelRoutes(upstreamId.value, names)
    ElMessage.success(`已创建 ${syncReport.value.added.length} 条路由`)
    emit('saved')
    await fetchModels()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    syncRunning.value = false
  }
}

function finish() {
  visible.value = false
}

function gotoRoutes() {
  visible.value = false
  emit('goto-routes')
}
</script>

<style scoped>
.api-key-block {
  width: 100%;
}
.oauth-state {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 8px 0 6px;
  flex-wrap: wrap;
}
.devin-code {
  width: 260px;
}
.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}
.steps {
  margin-bottom: 18px;
}
.step-link {
  border: 0;
  padding: 0;
  background: none;
  color: var(--nx-accent);
  font: inherit;
  cursor: pointer;
}
.step-link:hover {
  text-decoration: underline;
}
.step-link:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: 2px;
  border-radius: var(--nx-radius-sm);
}
@media (max-width: 839px) {
  /* 手机触控：步骤标题上的回退链接 ≥ 40px（--nx-touch） */
  .step-link {
    display: inline-flex;
    align-items: center;
    min-height: var(--nx-touch);
  }
}
.re-edit-hint {
  margin-bottom: 12px;
}
.test-actions {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
  margin-top: 8px;
}
.step-body {
  min-height: 220px;
}
.preset-list {
  max-height: 380px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.preset-item {
  border: 1px solid var(--nx-card-subtle-border);
  border-radius: var(--nx-radius-md);
  padding: var(--nx-space-3);
  background: var(--nx-card-bg);
  cursor: pointer;
  transition: border-color var(--nx-dur-fast) var(--nx-ease),
    background-color var(--nx-dur-fast) var(--nx-ease);
}
.preset-item:hover {
  border-color: var(--nx-border-strong);
  background: var(--nx-subtle);
}
.preset-item.active {
  border-color: var(--nx-accent);
  background: var(--nx-accent-soft);
}
/* 选中态：浅绿底上的文字用 accent-hover 保证对比度 */
.preset-item.active .preset-name {
  color: var(--nx-accent-hover);
}
.preset-head {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 4px;
}
.preset-name {
  font-weight: 600;
  color: var(--nx-text);
}
.check {
  margin-left: auto;
  color: var(--nx-accent);
}
.domain-hint {
  margin: -6px 0 10px;
  padding: 8px 10px;
  border-radius: var(--nx-radius);
  background: var(--nx-accent-soft);
  color: var(--nx-text-2);
}
.conflict {
  color: var(--nx-warning-strong);
  padding-left: 100px;
}
.group-title {
  margin: 16px 0 8px;
  font-size: var(--nx-font-body);
  font-weight: 600;
  color: var(--nx-text);
}
.sync-actions {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
  margin-top: 8px;
}
.report {
  margin-top: 12px;
}
</style>
