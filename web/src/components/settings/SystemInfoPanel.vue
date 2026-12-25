<template>
  <div class="system-panel" v-loading="pageLoading">
    <el-card shadow="never" class="section-card">
      <template #header>
        <div class="card-title"><span>网关信息</span></div>
      </template>
      <el-descriptions :column="descColumns" border>
        <el-descriptions-item label="版本">
          <span class="mono">{{ version?.version ?? '-' }}</span>
        </el-descriptions-item>
        <el-descriptions-item label="启动时间">{{ fmtTime(version?.started_at) }}</el-descriptions-item>
      </el-descriptions>
    </el-card>

    <el-card shadow="never" class="section-card">
      <template #header>
        <div class="card-title">
          <span>反向代理诊断</span>
          <el-button link type="primary" :loading="diagLoading" :icon="Refresh" @click="loadDiag">
            重新检测
          </el-button>
        </div>
      </template>
      <div class="hint mb-3">
        检测本次浏览器请求链路上后端实际收到的 Host、协议、客户端 IP 与可信代理判定；
        API 客户端（curl/SDK）的链路可能不同。
      </div>
      <div v-if="!diag && diagLoading" class="hint">正在检测…</div>
      <el-descriptions v-if="diag" :column="descColumns" border>
        <el-descriptions-item label="访问地址">
          <span class="mono">{{ diag.request.scheme }}://{{ diag.request.host || '-' }}</span>
        </el-descriptions-item>
        <el-descriptions-item label="部署前缀">
          {{ diag.deployment_prefix || '根路径 /' }}
        </el-descriptions-item>
        <el-descriptions-item label="客户端 IP">
          <span class="mono">{{ diag.client.client_ip || '未知' }}</span>
          <span class="hint ml-2">（来源 {{ diag.client.source }}）</span>
        </el-descriptions-item>
        <el-descriptions-item label="TCP 对端">
          <span class="mono">{{ diag.client.peer_addr || '-' }}</span>
          <el-tag effect="plain"
            :type="diag.client.peer_trusted ? 'success' : 'warning'"
            size="small"
            class="ml-2"
          >
            {{ diag.client.peer_trusted ? '可信代理' : '不可信' }}
          </el-tag>
        </el-descriptions-item>
        <el-descriptions-item label="可信代理配置" :span="descColumns">
          <span v-if="diag.trusted_proxies.length" class="mono">
            {{ diag.trusted_proxies.join(' · ') }}
          </span>
          <span v-else class="hint">未配置（转发头不采信）</span>
        </el-descriptions-item>
        <el-descriptions-item label="转发头" :span="descColumns">
          <div class="fwd-heads">
            <div>X-Forwarded-For：{{ diag.request.x_forwarded_for || '—' }}</div>
            <div>X-Real-IP：{{ diag.request.x_real_ip || '—' }}</div>
            <div>X-Forwarded-Proto：{{ diag.request.x_forwarded_proto || '—' }}</div>
            <div>X-Forwarded-Host：{{ diag.request.x_forwarded_host || '—' }}</div>
            <div>User-Agent：{{ diag.request.user_agent || '—' }}</div>
          </div>
        </el-descriptions-item>
      </el-descriptions>
      <div v-if="diag && diag.hints.length" class="diag-hints">
        <el-alert
          v-for="(h, i) in diag.hints"
          :key="i"
          type="warning"
          :closable="false"
          show-icon
          :title="h"
        />
      </div>
    </el-card>

    <el-card shadow="never" class="section-card">
      <template #header>
        <div class="card-title">
          <span>运行状态</span>
          <el-button link type="primary" :loading="statusLoading" :icon="Refresh" @click="loadStatus">刷新</el-button>
        </div>
      </template>
      <el-descriptions v-if="status" :column="descColumns" border>
        <el-descriptions-item label="运行时长">{{ fmtUptime(status.uptime_secs) }}</el-descriptions-item>
        <el-descriptions-item label="数据库">
          <el-tag effect="plain" :type="status.database.ok ? 'success' : 'danger'" size="small">
            {{ status.database.ok ? '正常' : '异常' }}
          </el-tag>
          <span class="hint ml-2">{{ status.database.latency_ms }}ms</span>
        </el-descriptions-item>
        <el-descriptions-item label="配置来源">{{ settingsSourceText }}</el-descriptions-item>
        <el-descriptions-item label="日志队列">
          <template v-if="status.logging.queue_capacity != null">
            {{ status.logging.queue_used }} / {{ status.logging.queue_capacity }}
            <span class="hint">（溢出 {{ status.logging.overflow_total }}）</span>
          </template>
          <span v-else>同步直写（无队列）</span>
        </el-descriptions-item>
        <el-descriptions-item label="WAL 兜底">
          {{ status.logging.wal_files }} 个文件 / {{ fmtBytes(status.logging.wal_bytes) }}
        </el-descriptions-item>
        <el-descriptions-item label="媒体轮询">
          {{ status.media_poller.interval_secs > 0 ? `每 ${status.media_poller.interval_secs}s` : '已停用' }}
          <span class="hint">（待回联任务 {{ status.media_poller.pending_tasks }}）</span>
        </el-descriptions-item>
        <el-descriptions-item label="熔断上游" :span="descColumns === 1 ? 1 : 2">
          <span v-if="status.breakers.length" class="tag-group">
            <el-tag v-for="b in status.breakers" :key="b.name" size="small" type="danger" effect="plain">
              {{ b.name }}（连续失败 {{ b.consecutive_failures }}<template v-if="b.disabled_by">，{{ b.disabled_by === 'manual' ? '手动禁用' : '自动熔断' }}</template>）
            </el-tag>
          </span>
          <span v-else class="hint">无</span>
        </el-descriptions-item>
      </el-descriptions>
      <template v-if="status?.recent_errors.length">
        <el-divider content-position="left">最近错误</el-divider>
        <el-table v-if="!isMobile" :data="status.recent_errors" size="small">
          <el-table-column label="时间" width="170">
            <template #default="{ row }">{{ fmtTime(row.ts) }}</template>
          </el-table-column>
          <el-table-column prop="model" label="模型" width="160" show-overflow-tooltip />
          <el-table-column prop="status" label="状态码" width="80" align="center" />
          <el-table-column prop="error" label="错误摘要" min-width="240" show-overflow-tooltip />
        </el-table>
        <div v-else class="error-cards nx-list-cards">
          <article v-for="(row, i) in status.recent_errors" :key="`${row.ts}-${i}`" class="error-card nx-list-card">
            <div class="error-card-head">
              <span class="mono">{{ fmtTime(row.ts) }}</span>
              <el-tag effect="plain" size="small">{{ row.status }}</el-tag>
            </div>
            <div class="error-card-model mono">{{ row.model || '-' }}</div>
            <div class="error-card-msg">{{ row.error }}</div>
          </article>
        </div>
      </template>
    </el-card>

    <el-card shadow="never" class="section-card">
      <template #header>
        <div class="card-title"><span>当前配置（YAML 文件视图）</span></div>
      </template>
      <div class="hint mb-3">
        <span class="mono">***</span> = 已设置；导出文件中的 <span class="mono">***</span> 回传即保持原值。
      </div>
      <div class="config-actions">
        <el-button type="primary" :loading="exporting" :disabled="exporting" :icon="Download" @click="exportYaml">
          导出 YAML
        </el-button>
        <el-button :icon="Upload" @click="openImport">导入 YAML/JSON</el-button>
        <el-button :loading="reloading" :disabled="reloading" :icon="Refresh" @click="reload">
          热加载配置
        </el-button>
      </div>
      <div v-if="configError" class="config-error">
        <el-alert type="error" :closable="false" show-icon :title="`配置内容加载失败：${configError}`">
          <el-button link type="primary" size="small" @click="loadConfig">重试</el-button>
        </el-alert>
      </div>
      <el-collapse v-model="configOpen" class="config-collapse">
        <el-collapse-item name="config">
          <template #title><span class="notes-title">配置内容（掩码 · JSON 序列化展示）</span></template>
          <pre v-if="configText" class="config-pre">{{ configText }}</pre>
          <div v-else class="hint">暂无配置。</div>
        </el-collapse-item>
      </el-collapse>
    </el-card>

    <el-card shadow="never" class="section-card">
      <template #header>
        <div class="card-title"><span>修改密码</span></div>
      </template>
      <p class="hint mb-3">直接修改当前账号的登录密码（新密码至少 8 位），无需再到右上角头像菜单操作。</p>
      <el-button type="primary" @click="pwdDlg?.open()">修改密码</el-button>
    </el-card>

    <!-- 修改密码弹窗（组件内部自带表单与提交，仅在此处唤起 open()） -->
    <ChangePwdDialog ref="pwdDlg" />

    <el-dialog v-model="importVisible" title="导入 YAML / JSON" class="dlg" :close-on-click-modal="false">
      <el-input
        v-model="importText"
        type="textarea"
        :rows="12"
        aria-label="导入的 YAML 或 JSON 配置内容"
        placeholder="粘贴 YAML 或 JSON 配置内容"
        class="w-full"
      />
      <el-upload
        :auto-upload="false"
        :show-file-list="false"
        accept=".yaml,.yml,.json"
        :on-change="onFileChange"
        class="import-upload"
      >
        <el-button :icon="Upload">选择文件（.yaml/.yml/.json）</el-button>
      </el-upload>
      <div class="hint mt-2">粘贴内容或选择本地文件；掩码字段 <span class="mono">***</span> 回传即保持原值。</div>
      <template #footer>
        <el-button @click="importVisible = false">取消</el-button>
        <el-button type="primary" :loading="savingConfig" :disabled="savingConfig" @click="doImport">
          写入并热加载
        </el-button>
      </template>
    </el-dialog>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { ElMessage, type UploadFile } from 'element-plus'
import { Download, Refresh, Upload } from '@element-plus/icons-vue'
import yaml from 'js-yaml'
import { configApi, systemApi } from '@/api'
import { errMsg } from '@/api/http'
import { fmtBytes, fmtTime, fmtUptime } from '@/utils/format'
import { downloadText } from '@/utils/download'
import { confirmDanger } from '@/utils/confirm'
import ChangePwdDialog from '@/components/common/ChangePwdDialog.vue'
import { useBreakpoint } from '@/composables/useBreakpoint'
import type { ConfigFileView, DiagnosticsResp, SystemStatusResp, VersionResp } from '@/api/types'

const version = ref<VersionResp | null>(null)
const diag = ref<DiagnosticsResp | null>(null)
const diagLoading = ref(false)
const status = ref<SystemStatusResp | null>(null)
const config = ref<ConfigFileView | null>(null)
const pageLoading = ref(false)
const statusLoading = ref(false)
const exporting = ref(false)
const reloading = ref(false)
const savingConfig = ref(false)
const configOpen = ref<string[]>(['config'])
/** 配置内容加载失败原因（卡片内可重试，不再只弹一次 toast 后静默空白） */
const configError = ref('')
const importVisible = ref(false)
const importText = ref('')

// 修改密码弹窗（expose 了 open()，仅在按钮点击时唤起）
const pwdDlg = ref<InstanceType<typeof ChangePwdDialog>>()

// el-descriptions 列数响应式：桌面 2 列，移动端 1 列
const { isMobile } = useBreakpoint()
const descColumns = computed(() => (isMobile.value ? 1 : 2))

const configText = computed(() =>
  config.value ? JSON.stringify(config.value, null, 2) : '',
)

const settingsSourceText = computed(() => {
  const s = status.value?.settings_sources
  if (!s || !Object.keys(s).length) return '-'
  const labels: Record<string, string> = { ui: '界面', file: 'YAML', env: '环境变量' }
  return Object.entries(s)
    .map(([k, n]) => `${labels[k] ?? k} ${n}`)
    .join(' · ')
})

async function loadStatus() {
  if (statusLoading.value) return // 防连点
  statusLoading.value = true
  try {
    status.value = await systemApi.status()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    statusLoading.value = false
  }
}

async function loadDiag() {
  if (diagLoading.value) return
  diagLoading.value = true
  try {
    diag.value = await systemApi.diagnostics()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    diagLoading.value = false
  }
}

async function loadVersion() {
  try {
    version.value = await systemApi.version()
  } catch (e) {
    ElMessage.error(errMsg(e))
  }
}

async function loadConfig() {
  try {
    config.value = await configApi.get()
    configError.value = ''
  } catch (e) {
    const msg = errMsg(e)
    configError.value = msg
    ElMessage.error(msg)
  }
}

function exportYaml() {
  if (!config.value) {
    ElMessage.warning('暂无配置')
    return
  }
  exporting.value = true
  try {
    const text = yaml.dump(config.value, { lineWidth: 120 })
    downloadText(text, 'config.yaml', 'application/x-yaml;charset=utf-8')
    ElMessage.success('已导出 config.yaml')
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    exporting.value = false
  }
}

async function reload() {
  if (reloading.value) return // 防连点
  reloading.value = true
  try {
    await configApi.reload()
    ElMessage.success('已仅重载 hot 运行参数（不覆盖 DB 业务实体）')
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    reloading.value = false
  }
}

function openImport() {
  importText.value = ''
  importVisible.value = true
}

function onFileChange(file: UploadFile) {
  const raw = file.raw
  if (!raw) return
  const reader = new FileReader()
  reader.onload = () => {
    importText.value = String(reader.result || '')
  }
  reader.readAsText(raw)
}

async function doImport() {
  if (savingConfig.value) return // 防重复提交
  if (!importText.value.trim()) {
    ElMessage.warning('请粘贴或选择 YAML/JSON 内容')
    return
  }
  let parsed: unknown
  try {
    parsed = yaml.load(importText.value)
  } catch (e) {
    ElMessage.error(`格式错误：${e instanceof Error ? e.message : String(e)}`)
    return
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
    ElMessage.error('配置必须为对象（键值）形式，不能是数组或标量')
    return
  }
  // 整包覆盖属危险操作：二次确认，说明将覆盖 config 文件并热加载
  const ok = await confirmDanger({
    title: '覆盖配置文件',
    message:
      '整包导入将整体覆盖当前 config 配置文件并立即热加载，未包含的配置项会恢复为默认值；' +
      '掩码字段 *** 回传保持原值。请确认内容无误后再继续。',
    confirmText: '覆盖并写入',
  })
  if (!ok) return
  savingConfig.value = true
  try {
    await configApi.put(parsed as ConfigFileView)
    ElMessage.success('已写入并热加载（敏感掩码字段保持原值）')
    importVisible.value = false
    importText.value = ''
    loadConfig()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    savingConfig.value = false
  }
}

onMounted(() => {
  pageLoading.value = true
  Promise.all([loadVersion(), loadConfig(), loadStatus(), loadDiag()]).finally(() => {
    pageLoading.value = false
  })
})
</script>

<style scoped>
.config-actions {
  display: flex;
  align-items: center;
  gap: var(--nx-space-3);
  flex-wrap: wrap;
}
.config-collapse {
  margin-top: var(--nx-space-3);
}
.config-error {
  margin-top: var(--nx-space-3);
}
.notes-title {
  font-size: var(--nx-font-body);
  font-weight: 600;
  color: var(--nx-text);
}
.config-pre {
  margin: 0;
  padding: var(--nx-space-3);
  border: 1px solid var(--nx-card-subtle-border);
  border-radius: var(--nx-radius-md);
  background: var(--nx-card-subtle-bg);
  white-space: pre-wrap;
  word-break: break-word;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: var(--nx-font-small);
  line-height: 1.6;
  max-height: 420px;
  overflow: auto;
}
.fwd-heads {
  font-size: var(--nx-font-caption);
  line-height: 1.8;
  word-break: break-all;
}
.diag-hints {
  margin-top: var(--nx-space-3);
  display: flex;
  flex-direction: column;
  gap: var(--nx-space-2);
}
.import-upload {
  margin-top: var(--nx-space-3);
}
/* 手机：最近错误改卡片列表，避免固定列宽导致横向滚动 */
.error-card {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.error-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.error-card-model {
  overflow-wrap: anywhere;
  color: var(--nx-text-2);
  font-size: var(--nx-font-small);
}
.error-card-msg {
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
  overflow-wrap: anywhere;
}

</style>
