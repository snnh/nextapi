<template>
  <el-card shadow="never" class="section-card filter-card usage-filter-bar">
    <!-- 移动端：默认收起，只留预设、生效条件数与刷新 -->
    <div v-if="isMobile" class="filter-mobile-bar">
      <span class="filter-meta">{{ presetLabel }}</span>
      <span class="spacer" />
      <el-button class="filter-toggle" @click="open = !open">
        筛选
        <span v-if="activeCount" class="filter-count">{{ activeCount }}</span>
        <el-icon class="filter-caret" :class="{ 'is-open': open }"><ArrowDown /></el-icon>
      </el-button>
      <el-button v-if="!open" type="primary" @click="refresh">刷新</el-button>
    </div>

    <div v-show="!isMobile || open">
      <!-- 时间：预设 + 实际区间 -->
      <div class="filter-row">
        <el-select v-model="rangePreset" class="filter-preset" aria-label="时间范围" @change="applyPreset">
          <el-option label="今日" value="today" />
          <el-option label="近 7 天" value="7d" />
          <el-option label="近 30 天" value="30d" />
          <el-option label="近 90 天" value="90d" />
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
          <el-button type="primary" @click="refresh">刷新</el-button>
          <el-button :disabled="activeCount === 0" @click="reset">重置</el-button>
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
        <el-button :disabled="activeCount === 0" @click="reset">重置</el-button>
        <el-button type="primary" @click="refresh">刷新</el-button>
      </div>

      <p class="filter-hint">
        <el-icon><InfoFilled /></el-icon>
        修改后自动刷新，两段共用；统计维度 / 币种与 request_id 在各段内单独设置。
      </p>
    </div>
  </el-card>
</template>

<script setup lang="ts">
// 用量页全局筛选条：用量统计与请求日志共用同一份条件，避免同一页面出现两套筛选。
import { computed, onMounted, ref } from 'vue'
import { ArrowDown, InfoFilled } from '@element-plus/icons-vue'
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
  resetSharedFilters,
  activeCount,
  bump,
} = useUsageFilters()
const { keys, upstreams, ensureLoaded } = useUsageOptions()
const { isMobile } = useBreakpoint()

const open = ref(false)
const presetLabel = computed(() => RANGE_PRESET_LABELS[rangePreset.value] ?? '自定义区间')

function keyLabel(k: ApiKeyRow): string {
  return `${k.name || '(未命名)'} · ${k.prefix}`
}

function refresh() {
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
.usage-filter-bar {
  margin-bottom: var(--nx-space-4);
}
.filter-hint {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: var(--nx-space-2) 0 0;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
}
@media (max-width: 800px) {
  .filter-hint {
    display: none;
  }
  /* 收起时只是一行摘要 + 两个按钮，内边距再收紧一档 */
  .usage-filter-bar :deep(.el-card__body) {
    padding: 8px 12px;
  }
}
</style>