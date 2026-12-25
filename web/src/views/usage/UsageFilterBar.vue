<template>
  <el-card shadow="never" class="section-card filter-card usage-filter-bar">
    <!-- 移动端：收起时只留摘要与筛选入口；展开后入口与收起并入首行，避免顶部重复占位 -->
    <div v-if="isMobile && !open" class="filter-mobile-bar">
      <span class="filter-meta" :title="mobileSummary">{{ mobileSummary }}</span>
      <span class="spacer" />
      <el-button
        class="filter-toggle"
        :aria-expanded="open"
        aria-controls="usage-filter-panel"
        @click="open = !open"
      >
        筛选
        <span v-if="totalActiveCount" class="filter-count">{{ totalActiveCount }}</span>
        <el-icon class="filter-caret" :class="{ 'is-open': open }"><ArrowDown /></el-icon>
      </el-button>
    </div>

    <div v-if="!isMobile || open" id="usage-filter-panel">
      <!-- 时间：预设 + 实际区间；移动端展开时同一行放筛选操作（重置 / 收起） -->
      <div class="filter-row filter-row-time">
        <el-select v-model="rangePreset" class="filter-preset" aria-label="时间范围" @change="applyPreset">
          <el-option label="今日" value="today" />
          <el-option label="近 7 天" value="7d" />
          <el-option label="近 30 天" value="30d" />
          <el-option label="近 90 天" value="90d" />
          <el-option label="近一年" value="1y" />
          <el-option label="全部时间" value="all" />
          <el-option label="自定义" value="custom" />
        </el-select>
        <el-date-picker
          v-if="!isMobile || rangePreset === 'custom'"
          v-model="range"
          class="filter-range"
          type="datetimerange"
          :shortcuts="TIME_SHORTCUTS"
          format="MM-DD HH:mm"
          range-separator="~"
          start-placeholder="开始时间"
          end-placeholder="结束时间"
          clearable
        />
        <div v-if="isMobile" class="filter-mobile-actions">
          <el-button link :disabled="totalActiveCount === 0" @click="reset">重置</el-button>
          <el-button
            circle
            :icon="ArrowUp"
            aria-expanded="true"
            aria-controls="usage-filter-panel"
            aria-label="收起筛选"
            title="收起筛选"
            @click="open = false"
          />
        </div>
      </div>

      <!-- 主条件：模型 / 密钥 / 上游 -->
      <div class="filter-row is-main">
        <el-input
          v-model="model"
          class="filter-input"
          aria-label="模型"
          placeholder="模型"
          clearable
          @keyup.enter="refresh"
        />
        <el-select v-model="keyId" class="filter-select" filterable clearable placeholder="全部密钥" aria-label="密钥">
          <el-option v-for="k in keys" :key="k.id" :label="keyLabel(k)" :value="k.id" />
        </el-select>
        <el-select
          v-model="upstreamId"
          class="filter-select"
          filterable
          clearable
          placeholder="全部上游"
          aria-label="上游"
        >
          <el-option v-for="u in upstreams" :key="u.id" :label="u.name" :value="u.id" />
        </el-select>
        <template v-if="!isMobile">
          <el-select v-model="statusGroup" class="filter-select" clearable placeholder="全部结果" aria-label="结果">
            <el-option v-for="o in STATUS_GROUP_OPTIONS" :key="o.value" :label="o.label" :value="o.value" />
          </el-select>
          <el-select v-model="streamOpt" class="filter-select filter-select--narrow" placeholder="流式：全部" aria-label="流式">
            <el-option label="流式：全部" value="" />
            <el-option label="流式：是" value="true" />
            <el-option label="流式：否" value="false" />
          </el-select>
          <el-select v-model="degradedOpt" class="filter-select filter-select--narrow" placeholder="降级：全部" aria-label="降级">
            <el-option label="降级：全部" value="" />
            <el-option label="降级：是" value="true" />
            <el-option label="降级：否" value="false" />
          </el-select>
        </template>
        <span class="spacer" />
        <template v-if="!isMobile">
          <el-button :disabled="totalActiveCount === 0" @click="reset">重置</el-button>
        </template>
      </div>

      <!-- 手机：补充条件单独一行，避免在主条件下横向挤压 -->
      <div v-if="isMobile" class="filter-row is-multi">
        <el-select v-model="statusGroup" class="filter-select" clearable placeholder="全部结果" aria-label="结果">
          <el-option v-for="o in STATUS_GROUP_OPTIONS" :key="o.value" :label="o.label" :value="o.value" />
        </el-select>
        <el-select v-model="streamOpt" class="filter-select filter-select--narrow" placeholder="流式：全部" aria-label="流式">
          <el-option label="流式：全部" value="" />
          <el-option label="流式：是" value="true" />
          <el-option label="流式：否" value="false" />
        </el-select>
        <el-select v-model="degradedOpt" class="filter-select filter-select--narrow" placeholder="降级：全部" aria-label="降级">
          <el-option label="降级：全部" value="" />
          <el-option label="降级：是" value="true" />
          <el-option label="降级：否" value="false" />
        </el-select>
      </div>

      <!-- 一行口径注：自动刷新语义统一在页头 autoRefreshHint，段内专属项在各自段头说明 -->
      <p class="filter-hint">
        <el-icon><InfoFilled /></el-icon>
        修改后自动生效，用量统计与请求日志共用同一份条件。
      </p>
      <p v-if="allTime" class="filter-warning">
        <el-icon><WarningFilled /></el-icon>
        全部时间会扫描明细数据；数据量大时统计/日志可能 30 秒超时，建议先缩小范围或分批导出。
      </p>
    </div>
  </el-card>
</template>

<script setup lang="ts">
// 用量页全局筛选条：用量统计与请求日志共用同一份条件，避免同一页面出现两套筛选。
import { computed, onMounted, ref } from 'vue'
import { ArrowDown, ArrowUp, InfoFilled, WarningFilled } from '@element-plus/icons-vue'
import { ElMessage } from 'element-plus'
import { errMsg } from '@/api/http'
import type { ApiKeyRow } from '@/api/types'
import { RANGE_PRESET_LABELS } from '@/utils/consts'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { STATUS_GROUP_OPTIONS, TIME_SHORTCUTS, useUsageFilters } from '@/composables/useUsageFilters'
import { useUsageOptions } from '@/composables/useUsageOptions'

const {
  range,
  rangePreset,
  model,
  keyId,
  upstreamId,
  statusGroup,
  streamOpt,
  degradedOpt,
  applyPreset,
  refreshRollingRange,
  resetSharedFilters,
  totalActiveCount,
  bump,
} = useUsageFilters()
const { keys, upstreams, ensureLoaded } = useUsageOptions()
const { isMobile } = useBreakpoint()

const open = ref(false)
const presetLabel = computed(() => RANGE_PRESET_LABELS[rangePreset.value] ?? '自定义区间')
const allTime = computed(() => rangePreset.value === 'all')
/** 移动端收起态摘要：预设 + 已生效的主要条件（不含日志专属条件，数量见筛选角标） */
const mobileSummary = computed(() => {
  const parts = [presetLabel.value]
  const status = STATUS_GROUP_OPTIONS.find((o) => o.value === statusGroup.value)
  if (status) parts.push(status.label)
  if (model.value) parts.push(model.value)
  if (keyId.value) {
    const k = keys.value.find((x) => x.id === keyId.value)
    if (k) parts.push(k.name || k.prefix)
  }
  if (upstreamId.value) {
    const u = upstreams.value.find((x) => x.id === upstreamId.value)
    if (u) parts.push(u.name)
  }
  if (streamOpt.value) parts.push(streamOpt.value === 'true' ? '流式' : '非流式')
  if (degradedOpt.value) parts.push(degradedOpt.value === 'true' ? '已降级' : '未降级')
  return parts.join(' · ')
})

function keyLabel(k: ApiKeyRow): string {
  return `${k.name || '(未命名)'} · ${k.prefix}`
}

function refresh() {
  // 手动刷新先推进滚动区间，再立即广播；broadcast=false 避免 400ms 后重复请求。
  refreshRollingRange(false)
  bump()
}

function reset() {
  resetSharedFilters()
  bump()
}

onMounted(() => {
  ensureLoaded().catch((e) => ElMessage.error(`Key/上游选项加载失败：${errMsg(e)}`))
})
</script>

<style scoped>
/* 口径注 / 全部时间警示：仅本页使用的两行说明，其余筛选样式全部复用全局
   .filter-card / .filter-row / .filter-* 配方，页面不再自建副本 */
.filter-hint,
.filter-warning {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  margin: var(--nx-space-2) 0 0;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
}
.filter-warning {
  color: var(--nx-warning);
}

@media (max-width: 839px) {
  .filter-hint {
    display: none;
  }
  .filter-warning {
    margin-top: var(--nx-space-2);
  }
  /* 卡片内边距收紧一档：手机首屏把空间留给数据 */
  .usage-filter-bar :deep(.el-card__body) {
    padding: var(--nx-space-2) var(--nx-space-3);
  }
  /* 首行：时间预设 + 重置 / 收起；自定义区间时日期选择独占下一行 */
  .filter-row-time {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--nx-space-2);
  }
  .filter-row-time > .filter-preset {
    grid-column: 1;
    grid-row: 1;
    width: 100%;
    max-width: none;
  }
  /* Element 的日期选择器根节点不带 scoped 属性，需用 :deep 覆盖其固定 400px 宽度 */
  .filter-row-time > :deep(.filter-range) {
    grid-column: 1 / -1;
    grid-row: 2;
    width: 100%;
    max-width: none;
    min-width: 0;
  }
  .filter-mobile-actions {
    grid-column: 2;
    grid-row: 1;
    display: flex;
    align-items: center;
    gap: var(--nx-space-1);
    justify-self: end;
  }
  .filter-mobile-actions .el-button {
    margin-left: 0;
  }
}
</style>