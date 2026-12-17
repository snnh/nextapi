<template>
  <div class="update-panel">
    <el-card shadow="never" class="section-card">
      <template #header>
        <div class="card-title"><span>更新检查现状</span></div>
      </template>
      <div v-if="updateItems.length" class="summary-grid">
        <div v-for="it in updateItems" :key="it.key" class="summary-item">
          <span class="summary-label">{{ it.label }}</span>
          <span class="summary-value mono">{{ it.value }}</span>
        </div>
      </div>
      <div v-else class="hint">暂无 update_check.* 配置项。</div>
      <div class="hint mt-2">
        修改请到「运行参数 → 更新检查」分组。
        <el-button link type="primary" size="small" @click="emit('goto-runtime')">
          前往运行参数 →
        </el-button>
      </div>
      <el-button
        type="primary"
        :loading="checking"
        :disabled="checking"
        :icon="Refresh"
        class="check-btn"
        @click="check"
      >
        立即检查更新
      </el-button>
    </el-card>

    <el-alert
      v-if="needRepoHint"
      type="warning"
      :closable="false"
      show-icon
      title="未配置仓库：请先在「运行参数 → 更新检查」填写 update_check.repo（如 owner/nextapi）。"
      class="mb-4"
    >
      <el-button link type="primary" size="small" @click="emit('goto-runtime')">
        前往运行参数 →
      </el-button>
    </el-alert>

    <div v-if="!resp && !checking && !needRepoHint" class="hint check-hint">
      尚未检查：点击上方「立即检查更新」获取最新版本。
    </div>

    <el-card v-if="resp" shadow="never" class="section-card">
      <template #header>
        <div class="card-title"><span>检查结果</span></div>
      </template>

      <div class="version-row">
        <div class="version-cell">
          <span class="version-sub">当前版本</span>
          <span class="version-big mono">{{ resp.current_version }}</span>
        </div>
        <el-icon class="version-arrow" :size="18"><Right /></el-icon>
        <div class="version-cell">
          <span class="version-sub">最新版本</span>
          <span class="version-big mono">{{ resp.latest_version }}</span>
        </div>
        <el-tag :type="resp.update_available ? 'danger' : 'success'" size="small" effect="plain" class="version-tag">
          {{ resp.update_available ? '可更新' : '已是最新' }}
        </el-tag>
      </div>

      <el-descriptions :column="1" border class="release-desc">
        <el-descriptions-item label="发布名">
          <span class="mono">{{ resp.release_name || '—' }}</span>
        </el-descriptions-item>
        <el-descriptions-item label="发布时间">
          {{ fmtTime(resp.published_at) }}
        </el-descriptions-item>
        <el-descriptions-item label="发布页面">
          <el-link v-if="safeReleaseUrl" type="primary" :href="safeReleaseUrl" target="_blank" rel="noopener noreferrer">
            {{ resp.html_url }}
          </el-link>
          <span v-else>—</span>
        </el-descriptions-item>
      </el-descriptions>

      <el-collapse v-if="resp.release_notes" class="notes-collapse">
        <el-collapse-item name="notes">
          <template #title>
            <span class="notes-title">更新说明</span>
          </template>
          <pre class="notes-pre">{{ resp.release_notes }}</pre>
        </el-collapse-item>
      </el-collapse>
    </el-card>
  </div>
</template>

<script setup lang="ts">
import { isSafeExternalUrl } from '@/utils/base'
import { computed, ref } from 'vue'
import { ElMessage } from 'element-plus'
import { Refresh, Right } from '@element-plus/icons-vue'
import type { AxiosError } from 'axios'
import { systemApi } from '@/api'
import { errMsg } from '@/api/http'
import { fmtTime } from '@/utils/format'
import type { CheckUpdateResp, SettingItem } from '@/api/types'
import { SETTING_FIELDS, shortKey } from './fields'

const props = defineProps<{ settings: SettingItem[] }>()
const emit = defineEmits<{ (e: 'goto-runtime'): void }>()

const checking = ref(false)
const resp = ref<CheckUpdateResp | null>(null)
const safeReleaseUrl = computed(() =>
  isSafeExternalUrl(resp.value?.html_url) ? resp.value!.html_url : '',
)
const needRepoHint = ref(false)

const updateItems = computed(() => {
  return props.settings
    .filter((s) => s.key.startsWith('update_check.'))
    .map((s) => {
      const f = SETTING_FIELDS[s.key]
      return { key: s.key, label: f?.label ?? shortKey(s.key), value: fmtVal(s.value) }
    })
})

function fmtVal(v: SettingItem['value']): string {
  if (Array.isArray(v)) return v.length ? v.join(', ') : '[]'
  if (v === null || v === undefined || v === '') return '（未设置）'
  if (typeof v === 'boolean') return v ? '是' : '否'
  return String(v)
}

async function check() {
  if (checking.value) return // 防重复点击：一次检查只发一个请求
  checking.value = true
  // 新一轮检查前清空上次结果与提示：避免失败时残留旧版本对比
  resp.value = null
  needRepoHint.value = false
  try {
    resp.value = await systemApi.checkUpdate()
  } catch (e) {
    const status = (e as AxiosError).response?.status
    if (status === 400) {
      // 仓库未配置：顶部警告条已说明，不再重复弹错误 toast
      needRepoHint.value = true
      return
    }
    ElMessage.error(errMsg(e))
  } finally {
    checking.value = false
  }
}
</script>

<style scoped>
.summary-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: var(--nx-space-2);
}
.summary-item {
  display: flex;
  flex-direction: column;
  gap: var(--nx-space-1);
  padding: var(--nx-space-2) var(--nx-space-3);
  border: 1px solid var(--nx-card-subtle-border);
  border-radius: var(--nx-radius-md);
  background: var(--nx-card-subtle-bg);
}
.summary-label {
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.summary-value {
  color: var(--nx-text);
  font-size: var(--nx-font-body);
  word-break: break-all;
}
.check-btn {
  margin-top: var(--nx-space-4);
}
.check-hint {
  margin-bottom: var(--nx-space-4);
}
.version-row {
  display: flex;
  align-items: center;
  gap: var(--nx-space-5);
  flex-wrap: wrap;
  margin-bottom: var(--nx-space-4);
}
.version-cell {
  display: flex;
  flex-direction: column;
  gap: var(--nx-space-1);
}
.version-sub {
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.version-big {
  color: var(--nx-text);
  font-size: var(--nx-font-stat);
  font-weight: 600;
}
.version-arrow {
  color: var(--nx-text-3);
}
.version-tag {
  font-size: var(--nx-font-body);
}
.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}
.release-desc {
  margin-bottom: var(--nx-space-3);
}
.notes-collapse {
  margin-top: var(--nx-space-1);
}
.notes-title {
  color: var(--nx-text);
  font-size: var(--nx-font-body);
  font-weight: 600;
}
.notes-pre {
  margin: 0;
  padding: var(--nx-space-3);
  border: 1px solid var(--nx-card-subtle-border);
  border-radius: var(--nx-radius-md);
  background: var(--nx-card-subtle-bg);
  white-space: pre-wrap;
  word-break: break-word;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: var(--nx-font-small);
  line-height: 1.7;
  max-height: 360px;
  overflow: auto;
}
</style>
