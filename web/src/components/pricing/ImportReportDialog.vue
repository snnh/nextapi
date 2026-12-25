<template>
  <el-dialog
    :model-value="modelValue"
    :title="titleText"
    class="dlg"
    :close-on-click-modal="false"
    @update:model-value="(v: boolean) => emit('update:modelValue', v)"
  >
    <template v-if="report">
      <el-alert
        v-if="report.dry_run"
        type="warning"
        :closable="false"
        show-icon
        title="预览模式：此次未落库，确认无误后请点击「确认导入」"
        class="mb-2"
      />
      <div v-if="report.dry_run" class="hint upsert-note">
        导入按（上游 + 模型 + 计价单位 + 币种 + 维度）幂等键 upsert：同键已有规则会被覆盖，其他条目不受影响。
      </div>
      <el-alert
        v-else
        :type="report.failed.length ? 'warning' : 'success'"
        :closable="false"
        show-icon
        :title="`导入完成：共 ${report.total} 条，成功 ${report.succeeded}，跳过 ${report.skipped}，失败 ${report.failed.length}`"
        class="mb-3"
      />

      <div class="report-stats">
        <div class="stat">
          <span class="stat-num">{{ report.total }}</span>
          <span class="stat-label">总数</span>
        </div>
        <div class="stat">
          <span class="stat-num success">{{ report.succeeded }}</span>
          <span class="stat-label">成功</span>
        </div>
        <div class="stat">
          <span class="stat-num skip">{{ report.skipped }}</span>
          <span class="stat-label">跳过</span>
        </div>
        <div class="stat">
          <span class="stat-num" :class="report.failed.length ? 'danger' : 'success'">
            {{ report.failed.length }}
          </span>
          <span class="stat-label">失败</span>
        </div>
      </div>

      <template v-if="report.failed.length">
        <el-divider content-position="left">失败明细</el-divider>
        <div class="failed-actions">
          <span class="hint">共 {{ report.failed.length }} 条失败，可复制清单离线排查</span>
          <el-button
            size="small"
            :icon="CopyDocument"
            :loading="copying"
            @click="copyFailed"
          >
            复制失败清单
          </el-button>
        </div>
        <el-table :data="report.failed" size="small" max-height="280">
          <el-table-column prop="index" label="序号" width="68" align="right" />
          <el-table-column label="上游" min-width="110" show-overflow-tooltip>
            <template #default="{ row }">{{ row.upstream || '—' }}</template>
          </el-table-column>
          <el-table-column label="模型" min-width="140" show-overflow-tooltip>
            <template #default="{ row }">{{ row.model_id || '—' }}</template>
          </el-table-column>
          <el-table-column label="单位" width="120" show-overflow-tooltip>
            <template #default="{ row }">{{ row.unit ? UNIT_LABEL(row.unit) : '—' }}</template>
          </el-table-column>
          <el-table-column prop="reason" label="原因" min-width="180" show-overflow-tooltip />
        </el-table>
      </template>
    </template>
    <EmptyState v-else title="无报告数据" />

    <template #footer>
      <el-button @click="emit('update:modelValue', false)">关闭</el-button>
      <el-button
        v-if="report && report.dry_run"
        type="primary"
        :loading="confirmLoading"
        :disabled="report.succeeded === 0"
        @click="emit('confirm')"
      >
        确认导入
      </el-button>
    </template>
  </el-dialog>
</template>

<script setup lang="ts">
import EmptyState from '@/components/common/EmptyState.vue'
import { computed, ref } from 'vue'
import { CopyDocument } from '@element-plus/icons-vue'
import { copyText } from '@/utils/clipboard'
import { UNIT_LABEL } from '@/utils/consts'
import type { ImportReport } from '@/api/types'

const props = defineProps<{
  modelValue: boolean
  report: ImportReport | null
  confirmLoading?: boolean
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
  (e: 'confirm'): void
}>()

/** 标题区分 dry-run 预览（未写入）与正式导入（已写入）两种语义 */
const titleText = computed(() => {
  if (!props.report) return '导入报告'
  return props.report.dry_run ? '导入预览（未写入）' : '导入结果（已写入）'
})

const copying = ref(false)

/** 复制失败清单（制表符分隔，方便粘贴到表格/Issue） */
async function copyFailed() {
  if (!props.report?.failed.length || copying.value) return
  const lines = ['序号\t上游\t模型\t单位\t原因']
  for (const f of props.report.failed) {
    lines.push(
      [
        String(f.index),
        f.upstream || '',
        f.model_id || '',
        f.unit ? UNIT_LABEL(f.unit) : '',
        f.reason,
      ].join('\t'),
    )
  }
  copying.value = true
  try {
    await copyText(lines.join('\n'), '已复制失败清单')
  } finally {
    copying.value = false
  }
}
</script>

<style scoped>
.upsert-note {
  margin: 0 0 12px;
  line-height: 1.6;
}

.report-stats {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: var(--nx-space-2);
  margin-bottom: 8px;
}
.stat {
  display: flex;
  flex-direction: column;
  align-items: center;
  min-width: 0;
  padding: var(--nx-space-2) var(--nx-space-3);
  border: 1px solid var(--nx-card-subtle-border);
  border-radius: var(--nx-radius-md);
  background: var(--nx-card-subtle-bg);
}
@media (max-width: 599px) {
  .report-stats {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
.stat-num {
  font-size: var(--nx-font-stat);
  font-weight: 600;
  color: var(--nx-text);
  font-variant-numeric: tabular-nums;
}
.stat-num.success {
  color: var(--nx-success);
}
.stat-num.skip {
  color: var(--nx-warning-strong);
}
.stat-num.danger {
  color: var(--nx-danger);
}
.stat-label {
  font-size: var(--nx-font-caption);
  color: var(--nx-text-3);
  margin-top: 2px;
}
.failed-actions {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  margin-bottom: 8px;
}
</style>
