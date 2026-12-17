<template>
  <el-card shadow="never" class="section-card filter-card usage-filter-bar">
    <!-- 移动端：默认收起，只留预设、生效条件数与刷新 -->
    <div v-if="isMobile" class="filter-mobile-bar">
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

    <div v-show="!isMobile || open" id="usage-filter-panel">
      <!-- 时间：预设 + 实际区间 -->
      <div class="filter-row">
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

      <div v-if="isMobile" class="filter-actions-mobile">
        <el-button :disabled="totalActiveCount === 0" @click="reset">重置筛选</el-button>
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
import { ArrowDown, InfoFilled, WarningFilled } from '@element-plus/icons-vue'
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
  /* 收起时只是一行摘要 + 两个按钮，内边距再收紧一档 */
  .usage-filter-bar :deep(.el-card__body) {
    padding: var(--nx-space-2) var(--nx-space-3);
  }
}

/* 平板（600–839px）：操作行的排布与全局只在 ≤599px 生效的 .filter-actions-mobile
   对齐，避免这一段断点区间裸奔；≤599px 交给全局配方，不在这里重复声明 */
@media (min-width: 600px) and (max-width: 839px) {
  .filter-actions-mobile {
    display: flex;
    justify-content: flex-end;
    gap: var(--nx-space-2);
    margin-top: var(--nx-space-3);
  }
  .filter-actions-mobile .el-button {
    margin-left: 0;
  }
}

@media (max-width: 599px) {
  /* 本页操作行只有一个「重置筛选」：全局两列栅格里让它独占整行 */
  .filter-actions-mobile {
    grid-template-columns: 1fr;
  }
  .filter-actions-mobile .el-button {
    width: 100%;
  }
}
</style>