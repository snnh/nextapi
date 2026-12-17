<template>
  <div v-if="resp" class="preview-panel">
    <el-alert
      v-if="!resp.priced"
      type="warning"
      :closable="false"
      show-icon
      title="该模型未设置价格：本次请求不计价（成本记 NULL 并提示未定价）"
      class="mb-4"
    />

    <!-- 手机：收起数量 / 单价 / 命中分段三列，折到「计价单位」列的副行，避免表格宽于弹窗 -->
    <el-table :data="resp.lines" size="small" empty-text="无可计价行">
      <el-table-column label="计价单位" :min-width="isMobile ? 150 : 180">
        <template #default="{ row }">
          <div>{{ UNIT_LABEL(row.unit) }}</div>
          <template v-if="isMobile">
            <div class="sub-line">{{ fmtMoney(row.price) }} {{ priceDenom(row.unit) }} × {{ fmtInt(Number(row.quantity)) }}</div>
            <div v-if="row.matched_segment" class="sub-line">分段 {{ row.matched_segment }}</div>
          </template>
        </template>
      </el-table-column>
      <el-table-column v-if="!isMobile" label="数量" min-width="110" align="right">
        <template #default="{ row }">{{ fmtInt(Number(row.quantity)) }}</template>
      </el-table-column>
      <el-table-column v-if="!isMobile" label="单价" min-width="140" align="right">
        <template #default="{ row }">{{ fmtMoney(row.price) }} {{ priceDenom(row.unit) }}</template>
      </el-table-column>
      <el-table-column label="成本" :min-width="isMobile ? 100 : 120" align="right">
        <template #default="{ row }">{{ fmtMoney(row.cost) }}</template>
      </el-table-column>
      <el-table-column v-if="!isMobile" label="命中分段" min-width="160">
        <template #default="{ row }">
          <el-tooltip v-if="segDetailLines(row)" placement="top">
            <template #content>
              <div v-for="(l, i) in segDetailLines(row)" :key="i" class="seg-tip">{{ l }}</div>
            </template>
            <span>{{ row.matched_segment }}</span>
          </el-tooltip>
          <span v-else-if="row.matched_segment">{{ row.matched_segment }}</span>
          <span v-else class="hint">无（base_price）</span>
        </template>
      </el-table-column>
    </el-table>

    <div class="total-card">
      <div class="total-item">
        <span class="total-label">合计（CNY）</span>
        <span class="total-amount">{{ fmtMoney(resp.cost_cny) }}</span>
      </div>
      <div class="total-item">
        <span class="total-label">合计（USD）</span>
        <span class="total-amount">{{ fmtMoney(resp.cost_usd) }}</span>
      </div>
    </div>

    <el-collapse class="json-collapse">
      <el-collapse-item name="price_used" title="price_used（命中的价格规则明细）">
        <pre class="mono code-block json-pre">{{ jsonOf(resp.price_used) }}</pre>
      </el-collapse-item>
      <el-collapse-item name="fx_snapshot" title="fx_snapshot（汇率快照）">
        <pre class="mono code-block json-pre">{{ jsonOf(resp.fx_snapshot) }}</pre>
      </el-collapse-item>
    </el-collapse>
  </div>
  <!-- 无结果时引导空态 -->
  <EmptyState
    v-else
    class="preview-empty"
    title="尚未试算"
    description="填写左侧用量后点击试算"
  />
</template>

<script setup lang="ts">
import EmptyState from '@/components/common/EmptyState.vue'
import { UNIT_LABEL } from '@/utils/consts'
import { fmtInt, fmtMoney } from '@/utils/format'
import { useBreakpoint } from '@/composables/useBreakpoint'
import type { PreviewLine, PreviewResp, PriceUnit } from '@/api/types'

const props = defineProps<{ resp: PreviewResp | null }>()

/** 手机：表格收起低优先列（数量 / 单价 / 命中分段），折到副行避免横向溢出 */
const { isMobile } = useBreakpoint()

function priceDenom(unit: PriceUnit): string {
  switch (unit) {
    case 'token_in':
    case 'token_out':
    case 'token_cache_write':
    case 'token_cache_read':
      return '/1M'
    case 'image':
      return '/张'
    case 'video_second':
      return '/秒'
    default:
      return ''
  }
}

/**
 * 命中分段的条件摘要（数据可得时）：后端不返回 weekday/时间窗等条件原文，
 * 只能从 price_used 中按 rule_id 匹配到命中行的 base_price/price 等字段做摘要。
 */
function segDetailLines(row: PreviewLine): string[] | null {
  if (!row.matched_segment) return null
  const used = props.resp?.price_used ?? []
  const hit = used.find((v) => {
    if (!v || typeof v !== 'object') return false
    const o = v as Record<string, unknown>
    return o.rule_id === row.rule_id && o.matched_segment === row.matched_segment
  })
  if (!hit || typeof hit !== 'object') return null
  const o = hit as Record<string, unknown>
  const lines: string[] = []
  lines.push(`命中分段：${row.matched_segment}`)
  if (o.price !== undefined && o.price !== null) {
    lines.push(`分段单价：${fmtMoney(String(o.price))} ${row.currency}`)
  }
  if (o.base_price !== undefined && o.base_price !== null) {
    lines.push(`基础单价：${fmtMoney(String(o.base_price))} ${row.currency}`)
  }
  if (typeof o.rule_id === 'string') lines.push(`规则 ID：${o.rule_id}`)
  return lines.length > 1 ? lines : null
}

function jsonOf(v: unknown): string {
  try {
    return JSON.stringify(v, null, 2)
  } catch {
    return String(v)
  }
}
</script>

<style scoped>
.preview-empty {
  padding: 12px 0 4px;
}
.seg-tip {
  font-size: var(--nx-font-caption);
  line-height: 1.6;
  white-space: nowrap;
}
.total-card {
  display: flex;
  flex-wrap: wrap;
  gap: var(--nx-space-4);
  margin-top: var(--nx-space-4);
  padding: var(--nx-space-3) var(--nx-space-4);
  border: 1px solid var(--nx-card-subtle-border);
  border-radius: var(--nx-radius-md);
  background: var(--nx-card-subtle-bg);
}
.total-item {
  display: flex;
  align-items: baseline;
  gap: var(--nx-space-2);
}
.total-label {
  font-size: var(--nx-font-caption);
  color: var(--nx-text-3);
}
.total-amount {
  font-size: var(--nx-font-lg);
  font-weight: 600;
  color: var(--nx-text);
  font-variant-numeric: tabular-nums;
}
.json-collapse {
  margin-top: var(--nx-space-3);
}
.json-pre {
  max-height: 260px;
  overflow: auto;
  font-size: var(--nx-font-caption);
  word-break: break-word;
}
</style>
