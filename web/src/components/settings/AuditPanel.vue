<template>
  <div class="audit-panel">
    <div class="toolbar">
      <el-input
        v-model="action"
        aria-label="按操作类型过滤"
        placeholder="按操作类型过滤（如 key.create）"
        clearable
        class="filter-input"
        @keyup.enter="search"
        @clear="search"
      />
      <el-input
        v-model="objectType"
        aria-label="按对象类型过滤"
        placeholder="按对象类型过滤（如 api_key）"
        clearable
        class="filter-input"
        @keyup.enter="search"
        @clear="search"
      />
      <el-button type="primary" :icon="Search" :loading="loading" @click="search">查询</el-button>
      <el-button :icon="Refresh" :disabled="loading" @click="reset">重置</el-button>
      <div class="spacer" />
      <ListViewToggle v-model="listView" />
      <span class="hint">管理端操作审计（登录 / 增删改 / 清理等）。</span>
    </div>

    <ErrorState v-if="listError" :message="`审计日志加载失败：${listError}`" @retry="load" />
    <el-card v-else shadow="never" class="section-card">
      <!-- 卡片视图：窄屏默认；宽屏可切换，时间、管理员与对象信息更集中 -->
      <div v-if="showCards" v-loading="loading" class="audit-cards">
        <EmptyState v-if="!rows.length && !loading" announce title="暂无审计日志" description="调整筛选条件或稍后再试" />
        <article v-for="row in rows" :key="row.id" class="audit-card card-subtle">
          <div class="audit-card-head">
            <el-tag size="small" type="primary" effect="plain" class="mono">{{ row.action }}</el-tag>
            <span class="audit-card-time">{{ fmtTime(row.created_at) }}</span>
          </div>
          <div class="audit-card-meta">
            <span v-if="row.admin_name">管理员 {{ row.admin_name }}</span>
            <span>{{ row.object_type || '—' }}</span>
            <CopyText v-if="row.object_id" :text="row.object_id" :truncate="18" copy-label="复制对象 ID" />
          </div>
          <div class="audit-card-meta">
            <span v-if="row.ip">IP <CopyText :text="row.ip" copy-label="复制 IP" /></span>
            <span v-else class="muted">无 IP</span>
          </div>
          <div v-if="hasSummary(row)" class="audit-card-foot">
            <el-button size="small" link type="primary" @click="showSummary(row)">查看摘要</el-button>
          </div>
        </article>
      </div>

      <el-table v-else :data="rows" v-loading="loading" size="small">
        <template #empty>
          <EmptyState v-if="!loading" announce title="暂无审计日志" description="调整筛选条件或稍后再试" />
        </template>
        <el-table-column v-if="!isMobile" label="时间" width="160">
          <template #default="{ row }">{{ fmtTime(row.created_at) }}</template>
        </el-table-column>
        <el-table-column v-if="!isMobile && !isTablet && !isDense" label="管理员" min-width="120">
          <template #default="{ row }">
            <span v-if="row.admin_name">{{ row.admin_name }}</span>
            <span v-else class="muted">—</span>
          </template>
        </el-table-column>
        <el-table-column label="动作" :min-width="isMobile ? 110 : 130">
          <template #default="{ row }">
            <el-tag size="small" type="primary" effect="plain" class="mono">{{ row.action }}</el-tag>
            <div v-if="isMobile" class="sub-line muted">
              {{ row.object_type || '-' }}
              <span v-if="row.object_id"> · {{ row.object_id.slice(0, 14) }}</span>
            </div>
            <div v-if="isMobile" class="sub-line muted">
              {{ fmtTime(row.created_at) }}<span v-if="row.ip"> · {{ row.ip }}</span>
            </div>
          </template>
        </el-table-column>
        <el-table-column v-if="!isMobile && !isCompact && !isTablet" prop="object_type" label="对象类型" min-width="120">
          <template #default="{ row }">
            <span v-if="row.object_type">{{ row.object_type }}</span>
            <span v-else class="muted">—</span>
          </template>
        </el-table-column>
        <el-table-column v-if="!isMobile" prop="object_id" label="对象 ID" min-width="200">
          <template #default="{ row }">
            <CopyText v-if="row.object_id" :text="row.object_id" :truncate="16" copy-label="复制对象 ID" />
            <span v-else class="muted">—</span>
          </template>
        </el-table-column>
        <el-table-column v-if="!isMobile && !isTablet && !isDense" prop="ip" label="IP" min-width="130">
          <template #default="{ row }">
            <CopyText v-if="row.ip" :text="row.ip" copy-label="复制 IP" />
            <span v-else class="muted">—</span>
          </template>
        </el-table-column>
        <el-table-column label="摘要" width="110" align="center">
          <template #default="{ row }">
            <el-button v-if="hasSummary(row)" size="small" link type="primary" @click="showSummary(row)">查看</el-button>
            <span v-else class="muted">—</span>
          </template>
        </el-table-column>
      </el-table>

      <TablePager
        v-model:page="page"
        v-model:size="pageSize"
        :total="total"
        :page-sizes="[20, 50, 100]"
        :reset-page-on-size-change="false"
        @update:page="load"
        @update:size="onSizeChange"
      />
    </el-card>

    <el-dialog v-model="summaryVisible" title="摘要详情" class="dlg">
      <pre class="summary-pre">{{ summaryText }}</pre>
      <template #footer>
        <el-button @click="summaryVisible = false">关闭</el-button>
        <el-button type="primary" :icon="CopyDocument" @click="copySummary">复制</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { ElMessage } from 'element-plus'
import { CopyDocument, Refresh, Search } from '@element-plus/icons-vue'
import { auditApi } from '@/api'
import { errMsg } from '@/api/http'
import { fmtTime } from '@/utils/format'
import { copyText } from '@/utils/clipboard'
import CopyText from '@/components/common/CopyText.vue'
import EmptyState from '@/components/common/EmptyState.vue'
import ErrorState from '@/components/common/ErrorState.vue'
import ListViewToggle from '@/components/common/ListViewToggle.vue'
import TablePager from '@/components/common/TablePager.vue'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { useListView } from '@/composables/useListView'
import type { AuditRow } from '@/api/types'

const { isMobile, isCompact, isTablet, isDense } = useBreakpoint()
const { viewMode: listView, isCard: showCards } = useListView('audit')
const rows = ref<AuditRow[]>([])
const total = ref(0)
const page = ref(1)
const pageSize = ref(50)
const action = ref('')
const objectType = ref('')
const loading = ref(false)
const listError = ref('')

const summaryVisible = ref(false)
const summaryJson = ref<Record<string, unknown> | null>(null)
const summaryText = ref('')

function hasSummary(row: AuditRow): boolean {
  return !!row.summary && Object.keys(row.summary).length > 0
}

function showSummary(row: AuditRow) {
  summaryJson.value = row.summary
  summaryText.value = JSON.stringify(row.summary, null, 2)
  summaryVisible.value = true
}

/** 复制当前摘要 JSON（同展示格式，缩进 2 空格） */
function copySummary() {
  if (!summaryJson.value) return
  copyText(JSON.stringify(summaryJson.value, null, 2))
}

// 请求序号：防翻页/筛选并发时旧响应覆盖
let loadSeq = 0

async function load() {
  const seq = ++loadSeq
  loading.value = true
  try {
    const r = await auditApi.list({
      page: page.value,
      page_size: pageSize.value,
      action: action.value.trim() || undefined,
      object_type: objectType.value.trim() || undefined,
    })
    if (seq !== loadSeq) return
    rows.value = r.items
    total.value = r.total
    listError.value = ''
  } catch (e) {
    if (seq !== loadSeq) return
    listError.value = errMsg(e)
    ElMessage.error(errMsg(e))
  } finally {
    if (seq === loadSeq) loading.value = false
  }
}

function search() {
  page.value = 1
  load()
}

function reset() {
  action.value = ''
  objectType.value = ''
  page.value = 1
  load()
}

function onSizeChange() {
  page.value = 1
  load()
}

onMounted(load)
</script>

<style scoped>
.filter-input {
  width: 200px;
}
.summary-pre {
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
  max-height: 60vh;
  overflow: auto;
}

/* 手机：审计卡片（外框走全局 .card-subtle，内层浅底卡不叠阴影） */
.audit-cards {
  display: flex;
  flex-direction: column;
  gap: var(--nx-space-2);
}
.audit-card {
  min-width: 0;
}
.audit-card-head {
  display: flex;
  align-items: flex-start;
  gap: var(--nx-space-2);
}
.audit-card-time {
  margin-left: auto;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
  white-space: nowrap;
}
.audit-card-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--nx-space-1) var(--nx-space-2);
  margin-top: var(--nx-space-1);
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
}
.audit-card-foot {
  margin-top: var(--nx-space-2);
  padding-top: var(--nx-space-2);
  border-top: 1px solid var(--nx-border-subtle);
}

@media (max-width: 599px) {
  /* 手机：两个过滤条件各占一行，查询/重置并排 */
  .audit-panel .toolbar .filter-input {
    flex: 1 0 100%;
    width: 100%;
  }
  .audit-panel .toolbar > .el-button {
    flex: 1 1 0;
    margin-left: 0;
  }
  .audit-panel .toolbar > .hint {
    flex: 1 0 100%;
  }
}

@media (min-width: 1100px) {
  .audit-cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(420px, 1fr));
    align-items: start;
  }
}
</style>
