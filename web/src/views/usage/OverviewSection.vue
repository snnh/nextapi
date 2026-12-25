<template>
  <div class="section-body">
    <!-- 段头：只放段名与段级操作；时间范围等设置留在筛选卡里 -->
    <div class="section-head">
      <div class="section-head-main">
        <h2 class="section-title">用量统计</h2>
        <span class="hint">
          {{ granularityHint }}<template v-if="lastLoadedAt">
            · 更新于 <span :title="fmtTime(lastLoadedAt)">{{ fmtLogTime(lastLoadedAt) }}</span>
          </template>
        </span>
      </div>
      <div class="section-head-actions overview-head-actions">
        <el-button
          type="primary"
          :plain="!isMobile"
          :text="isMobile"
          :icon="Download"
          :loading="exporting"
          :disabled="!hasData"
          title="导出 CSV"
          aria-label="导出 CSV"
          @click="exportCsv"
        >
          <span v-if="!isMobile">导出 CSV</span>
        </el-button>
      </div>
    </div>

    <!-- 段内选项：分组维度与展示币种（共享时间/模型等条件在上方全局筛选条） -->
    <div class="view-options">
      <span class="hint">统计选项</span>
      <el-select v-model="dimension" class="filter-select" placeholder="不分组（总量）" aria-label="分组维度">
        <el-option v-for="o in DIMENSION_OPTIONS" :key="o.value" :label="o.label" :value="o.value" />
      </el-select>
      <el-select v-model="currency" class="filter-currency" aria-label="币种">
        <el-option v-for="c in CURRENCIES" :key="c" :label="c" :value="c" />
      </el-select>
      <el-button v-if="dimension || currency !== 'CNY'" link type="primary" @click="resetSectionOptions()">
        重置统计选项
      </el-button>
    </div>

    <div>
      <!-- 刷新失败但仍有旧数据：保留内容并明确提示，不把页面打回空态 -->
      <el-alert
        v-if="loadError && hasData"
        class="stale-alert"
        type="warning"
        show-icon
        :closable="false"
        :title="`刷新失败，当前显示上次成功的数据：${loadError}`"
      />

      <!-- 汇总卡（跟着筛选范围走，不再单独成「梗概」段）；刷新时不遮罩，只补骨架 -->
      <StatCards :summary="summary" :currency="currency" :points="points" :loading="loading" />

      <!-- 趋势图 -->
      <el-card shadow="never" class="section-card">
        <template #header>
          <div class="chart-head">
            <span>{{ chartTitle }}</span>
            <!-- 手机：按钮组过窄且触控区不足，改用下拉（≥40px 触控高度）；桌面保留瞬时切换的按钮组 -->
            <div class="metric-switch">
              <el-select
                v-if="isMobile"
                v-model="metric"
                class="metric-select"
                aria-label="趋势指标"
              >
                <el-option v-for="m in METRIC_OPTIONS" :key="m.value" :label="m.label" :value="m.value" />
              </el-select>
              <el-radio-group v-else v-model="metric" size="small" aria-label="趋势指标">
                <el-radio-button v-for="m in METRIC_OPTIONS" :key="m.value" :value="m.value">
                  {{ m.label }}
                </el-radio-button>
              </el-radio-group>
            </div>
          </div>
        </template>
        <div ref="chartAnchor">
          <SkeletonBlock
            v-if="chartSkeleton || (hasData && !chartVisible)"
            :height="isMobile ? '240px' : '320px'"
            radius="10px"
          />
          <Suspense v-else-if="hasData">
            <EChart
              :option="chartOption"
              :height="isMobile ? '240px' : '320px'"
              :aria-label="chartAriaLabel"
            />
            <template #fallback>
              <SkeletonBlock :height="isMobile ? '240px' : '320px'" radius="10px" />
            </template>
          </Suspense>
          <ErrorState v-else-if="loadError" title="统计加载失败" :message="loadError" @retry="loadData" />
          <EmptyState v-else title="当前条件下暂无数据" description="调整时间范围或筛选条件后再试">
            <template #actions>
              <el-button @click="applyPreset('7d')">查看近 7 天</el-button>
              <el-button @click="applyPreset('all')">全部时间</el-button>
              <el-button v-if="totalActiveCount > 0" @click="clearAllFilters">清空筛选</el-button>
            </template>
          </EmptyState>
        </div>
        <div class="hint metric-note">
          <span class="metric-updated">
            <template v-if="lastLoadedAt">
              {{ granularityHint }} · 更新于
              <span :title="fmtTime(lastLoadedAt)">{{ fmtLogTime(lastLoadedAt) }}</span>{{ ' · ' }}
            </template>
            <template v-else>{{ granularityHint }}{{ ' · ' }}</template>
          </span>
          Token = 输入 + 输出 + 缓存读 + 缓存写；命中率只统计输入侧。
          <template v-if="axisThinned">
            · 当前 {{ bucketCount }} 个数据点，横轴标签已自动稀疏显示，数值在明细表与 CSV 中完整保留。
          </template>
        </div>
      </el-card>

      <div class="stats-split" :class="{ 'is-single': !dimension }">
      <!-- 维度明细表 -->
      <el-card v-if="dimension" shadow="never" class="section-card">
        <template #header>
          <div class="card-head-line">
            <span>维度明细</span>
            <span class="hint">{{ dimLabelText }}</span>
          </div>
        </template>
        <!-- 行数可能很多（桶 × 维度）：max-height 内部滚动 + row-key 稳定复渲染，不无限撑高页面 -->
        <el-table :data="detailRows" :row-key="detailRowKey" max-height="420" size="small">
          <el-table-column v-if="!isMobile && !isCompact" label="时间" :width="splitLayout ? 116 : 140">
            <template #default="{ row }">{{ row.bucketText }}</template>
          </el-table-column>
          <el-table-column label="维度" :min-width="isMobile ? 104 : isCompact ? 126 : 140" show-overflow-tooltip>
            <template #default="{ row }">
              <span>{{ row.dimLabel }}</span>
              <span v-if="isMobile || isCompact" class="hint dim-time">{{ row.bucketText }}</span>
            </template>
          </el-table-column>
          <el-table-column label="请求数" :width="splitLayout ? 84 : isMobile ? 60 : isCompact ? 78 : 104" align="right">
            <template #default="{ row }">{{ fmtInt(row.requests) }}</template>
          </el-table-column>
          <el-table-column v-if="!isTablet" label="错误" :width="splitLayout ? 68 : 88" align="right">
            <template #default="{ row }">{{ fmtInt(row.errors) }}</template>
          </el-table-column>
          <el-table-column v-if="!isMobile && !isCompact" label="Token（含缓存）" :width="splitLayout ? 120 : 148" align="right">
            <template #default="{ row }">{{ fmtTokens(totalTokensOf(row)) }}</template>
          </el-table-column>
          <el-table-column v-if="!isTablet" label="缓存命中" :width="splitLayout ? 100 : 116" align="right">
            <template #default="{ row }">{{ fmtTokens(row.cache_read_tokens ?? 0) }}</template>
          </el-table-column>
          <el-table-column v-if="!isTablet" label="命中率" :width="splitLayout ? 80 : 96" align="right">
            <template #default="{ row }">{{ fmtPctOrNull(hitRateOf(row)) }}</template>
          </el-table-column>
          <el-table-column label="成本" :width="isMobile ? 76 : isCompact ? 108 : 128" align="right">
            <template #default="{ row }">{{ fmtMoney(row.cost_display) }}</template>
          </el-table-column>
        </el-table>
        <div class="table-foot">
          <span class="hint">共 {{ detailRows.length }} 行 · 表内滚动查看</span>
          <span class="hint">
            {{ hourMode ? '按小时' : '按天' }}汇总 · 全量明细可用上方「导出 CSV」
          </span>
        </div>
      </el-card>

      <!-- 模型排行（P5-a 高级统计）：区间内 Top-N 模型，点击模型名钻取到日志页 -->
      <el-card shadow="never" class="section-card" v-loading="rankLoading">
        <template #header>
          <div class="rank-header">
            <span>模型排行 · Top {{ rankLimit }}</span>
            <div class="rank-actions">
              <el-select v-model="rankOrder" size="small" class="rank-sort" aria-label="排行排序">
                <el-option label="总 Token" value="total_tokens" />
                <el-option label="请求数" value="requests" />
                <el-option label="成本" value="cost" />
                <el-option label="缓存命中" value="cache_read" />
                <el-option label="错误数" value="errors" />
              </el-select>
              <el-select v-model="rankLimit" size="small" class="rank-limit" aria-label="排行条数">
                <el-option v-for="n in [10, 20, 50, 100]" :key="n" :label="`Top ${n}`" :value="n" />
              </el-select>
              <el-popover placement="bottom-end" :width="224" trigger="click">
                <template #reference>
                  <el-button
                    size="small"
                    plain
                    :icon="Setting"
                    aria-label="选择显示列"
                    title="选择显示列"
                  />
                </template>
                <div class="rank-col-picker">
                  <div class="rank-col-picker__head">
                    <span>显示列</span>
                    <el-button link type="primary" size="small" @click="resetRankColumns">
                      恢复默认
                    </el-button>
                  </div>
                  <el-checkbox-group
                    v-model="rankColKeys"
                    class="rank-col-picker__list"
                    @change="markCustom"
                  >
                    <el-checkbox v-for="c in RANK_COLUMNS" :key="c.key" :value="c.key">
                      {{ c.pickerLabel ?? c.label }}
                    </el-checkbox>
                  </el-checkbox-group>
                  <p class="hint">模型列固定显示，其余列可选；选择会记住。</p>
                </div>
              </el-popover>
              <el-tooltip content="导出排行 CSV" placement="top">
                <el-button
                  size="small"
                  plain
                  :icon="Download"
                  :loading="exportingRank"
                  :disabled="!rankRows.length"
                  aria-label="导出排行 CSV"
                  @click="exportRankCsv"
                />
              </el-tooltip>
            </div>
          </div>
        </template>
        <el-table v-if="rankRows.length" :data="rankRows" max-height="420" size="small">
          <el-table-column label="模型" :min-width="isMobile ? 110 : isCompact ? 140 : splitLayout ? 130 : 180">
            <template #default="{ row }">
              <!-- 钻取用原生 button：无 href 的 el-link 不可键盘聚焦，读屏/键盘用户无法触发 -->
              <button
                type="button"
                class="model-link"
                :title="row.model || ''"
                :aria-label="`查看模型 ${row.model || '(未记录)'} 的请求日志`"
                @click="drillToLogs(row.model)"
              >
                {{ row.model || '—' }}
              </button>
            </template>
          </el-table-column>
          <el-table-column
            v-for="c in visibleRankColumns"
            :key="c.key"
            :label="c.label"
            :width="isMobile && c.widthMobile ? c.widthMobile : c.width"
            align="right"
          >
            <template #default="{ row }">
              <template v-if="c.key === 'cost'">
                {{ c.fmt(row) }}
                <el-tooltip
                  v-if="row.cost_na_count > 0"
                  :content="`${row.cost_na_count} 条请求未计价`"
                  placement="top"
                >
                  <span class="cost-na">{{ row.cost_na_count }}</span>
                </el-tooltip>
              </template>
              <template v-else>{{ c.fmt(row) }}</template>
            </template>
          </el-table-column>
        </el-table>
        <ErrorState
          v-else-if="rankError"
          title="模型排行加载失败"
          :message="rankError"
          @retry="loadRank"
        />
        <EmptyState v-else title="当前条件下暂无模型数据" />
      </el-card>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
// 统计报表页：汇总卡 + 趋势图 + 维度明细 + CSV 导出
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import dayjs from 'dayjs'
import { ElMessage } from 'element-plus'
import { Download, Setting } from '@element-plus/icons-vue'
// 图表运行时按需加载：不进 UsageView 首屏 chunk，数据先渲染、图表块到达后接管。
const EChart = defineAsyncComponent(() => import('@/components/EChart.vue'))
/** 图表进入视口附近后才真正挂载（触发 ECharts async chunk 下载） */
const chartAnchor = ref<HTMLElement | null>(null)
const chartVisible = ref(false)
let chartObserver: IntersectionObserver | null = null
import StatCards from '@/components/stats/StatCards.vue'
import SkeletonBlock from '@/components/common/SkeletonBlock.vue'
import ErrorState from '@/components/common/ErrorState.vue'
import EmptyState from '@/components/common/EmptyState.vue'
import type { EChartsOption } from 'echarts'
import { statsApi } from '@/api'
import { errMsg } from '@/api/http'
import type {
  ModelRankOrder,
  ModelRankRow,
  SeriesDimension,
  SeriesPoint,
  StatsCurrency,
  StatsQuery,
  StatsSummary,
} from '@/api/types'
import { CURRENCIES, DIMENSION_OPTIONS, PROTOCOL_IN_LABELS } from '@/utils/consts'
import { downloadBlob } from '@/utils/download'
import {
  fmtDur,
  fmtInt,
  fmtLogTime,
  fmtMoney,
  fmtPct,
  fmtPctOrNull,
  fmtTime,
  fmtTokens,
} from '@/utils/format'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { useTheme } from '@/composables/useTheme'
import { useAccentColor } from '@/composables/useAccentColor'
import { readChartTheme } from '@/utils/chartTheme'
import { usePersistedColumns } from '@/composables/usePersistedColumns'
import { prefersReducedMotion } from '@/utils/scroll'
import { useUsageFilters } from '@/composables/useUsageFilters'
import { useUsageOptions } from '@/composables/useUsageOptions'

/** 趋势图指标：请求数 / 总 Token（含缓存）/ 缓存命中 Token / 缓存命中率 / 成本 */
type Metric = 'requests' | 'tokens' | 'cache' | 'hit' | 'cost'

// —— 筛选状态：与「请求日志」段共享（时间/模型/密钥/上游/结果/流式/降级）——
const {
  range,
  model,
  keyId,
  upstreamId,
  statusGroup,
  streamOpt,
  degradedOpt,
  refreshRollingRange,
  syncUrl,
  tick,
  rollingTick,
  resetNonce,
  totalActiveCount,
  applyPreset,
  resetSharedFilters,
  bump,
} = useUsageFilters()

// —— 统计段专属：分组维度与展示币种 ——
const dimension = ref<SeriesDimension>('')
const currency = ref<StatsCurrency>('CNY')
const { keys, upstreams, ensureLoaded } = useUsageOptions()
const metric = ref<Metric>('requests')
/** 指标切换项：桌面渲染按钮组、手机渲染下拉，共用同一份定义 */
const METRIC_OPTIONS: { value: Metric; label: string }[] = [
  { value: 'requests', label: '请求数' },
  { value: 'tokens', label: 'Token 数' },
  { value: 'cache', label: '缓存命中' },
  { value: 'hit', label: '命中率' },
  { value: 'cost', label: '成本' },
]
const { isMobile, isCompact, isTablet } = useBreakpoint()
const { resolved: themeResolved } = useTheme()
const { accent: accentColor } = useAccentColor()

/** 并排布局：>1400 且有维度明细（与 CSS 的 min-width: 1401px 对齐） */
const splitLayout = computed(() => !!dimension.value && !isTablet.value)

// —— 模型排行（-a）——
const route = useRoute()

const emit = defineEmits<{ 'drill-logs': [] }>()
const rankOrder = ref<ModelRankOrder>('total_tokens')
const rankLimit = ref(10)
const rankRows = ref<ModelRankRow[]>([])
/** 排行独立加载态（与整页 loading 解耦：排行慢不遮住已返回的主查询结果） */
const rankLoading = ref(false)
/** 排行加载失败原因（失败即清空行，空态常驻展示原因；错误期间禁用 CSV 导出） */
const rankError = ref('')

/** 排行可选列 key：与 `ModelRankRow` 字段同名（`cost` 对应 cost_display），便于通用渲染 */
type RankColKey =
  | 'requests'
  | 'errors'
  | 'total_tokens'
  | 'prompt_tokens'
  | 'completion_tokens'
  | 'cache_read_tokens'
  | 'cache_write_tokens'
  | 'cache_hit_rate'
  | 'avg_latency_ms'
  | 'cost'

interface RankColDef {
  key: RankColKey
  label: string
  /** 列选择器里的短标签（表头仍用 label，窄弹层不换行） */
  pickerLabel?: string
  width: number
  /** 窄屏列宽：默认只显示两列，避免 320px 下成本列被裁掉 */
  widthMobile?: number
  fmt: (r: ModelRankRow) => string
}

/** 列定义（顺序即表头顺序）；模型列固定在首位，不在此表内 */
const RANK_COLUMNS: RankColDef[] = [
  { key: 'requests', label: '请求数', width: 84, widthMobile: 64, fmt: (r) => fmtInt(r.requests) },
  { key: 'errors', label: '错误', width: 72, widthMobile: 56, fmt: (r) => fmtInt(r.errors) },
  {
    key: 'total_tokens',
    label: 'Token（含缓存）',
    pickerLabel: '总 Token',
    width: 132,
    widthMobile: 112,
    fmt: (r) => fmtTokens(r.total_tokens),
  },
  {
    key: 'prompt_tokens',
    label: '输入 Token',
    pickerLabel: '输入',
    width: 108,
    widthMobile: 92,
    fmt: (r) => fmtTokens(r.prompt_tokens),
  },
  {
    key: 'completion_tokens',
    label: '输出 Token',
    pickerLabel: '输出',
    width: 108,
    widthMobile: 92,
    fmt: (r) => fmtTokens(r.completion_tokens),
  },
  {
    key: 'cache_read_tokens',
    label: '缓存命中',
    width: 104,
    widthMobile: 92,
    fmt: (r) => fmtTokens(r.cache_read_tokens),
  },
  {
    key: 'cache_write_tokens',
    label: '缓存写',
    width: 104,
    widthMobile: 92,
    fmt: (r) => fmtTokens(r.cache_write_tokens),
  },
  { key: 'cache_hit_rate', label: '命中率', width: 88, widthMobile: 72, fmt: (r) => fmtPctOrNull(r.cache_hit_rate) },
  {
    key: 'avg_latency_ms',
    label: '平均延迟',
    pickerLabel: '延迟',
    width: 100,
    widthMobile: 84,
    fmt: (r) => fmtDur(r.avg_latency_ms),
  },
  { key: 'cost', label: '成本', width: 112, widthMobile: 76, fmt: (r) => fmtMoney(r.cost_display) },
]

/** 默认列：窄屏只留三列（避免横向滚动），宽屏接近原有的完整信息密度 */
function defaultRankCols(): RankColKey[] {
  if (isMobile.value) return ['requests', 'cost']
  if (isCompact.value || isTablet.value) return ['requests', 'total_tokens', 'cost']
  return [
    'requests',
    'errors',
    'total_tokens',
    'cache_read_tokens',
    'cache_hit_rate',
    'avg_latency_ms',
    'cost',
  ]
}

const { columns: rankColKeys, auto: rankColsAuto, markCustom, reset: resetRankColumns } =
  usePersistedColumns<RankColKey>({
    storageKey: 'nextapi.usage.rankCols',
    valid: RANK_COLUMNS.map((c) => c.key),
    defaultKeys: defaultRankCols,
    minimumOne: 'requests',
  })

const visibleRankColumns = computed(() =>
  RANK_COLUMNS.filter((c) => rankColKeys.value.includes(c.key)),
)

// 未自定义时列集合跟随断点（首个 mounted 才拿到真实断点）
watch([isMobile, isCompact, isTablet], () => {
  if (rankColsAuto.value) rankColKeys.value = defaultRankCols()
})

/** 总 Token（含缓存）：明细行与序列行同形状，统一在此计算 */
function totalTokensOf(r: {
  prompt_tokens?: number | null
  completion_tokens?: number | null
  cache_read_tokens?: number | null
  cache_write_tokens?: number | null
}): number {
  return (
    (r.prompt_tokens ?? 0) +
    (r.completion_tokens ?? 0) +
    (r.cache_read_tokens ?? 0) +
    (r.cache_write_tokens ?? 0)
  )
}

/** 输入侧缓存命中率 = cache_read / (prompt + cache_read + cache_write)；分母 0 → null。
 *  分量各自钳 0（与后端 stats::cache_hit_rate 同式），避免脏数据算出 >100%。 */
function hitRateOf(r: {
  prompt_tokens?: number | null
  cache_read_tokens?: number | null
  cache_write_tokens?: number | null
}): number | null {
  const cr = Math.max(0, r.cache_read_tokens ?? 0)
  const input =
    Math.max(0, r.prompt_tokens ?? 0) + cr + Math.max(0, r.cache_write_tokens ?? 0)
  if (input <= 0) return null
  return cr / input
}

/** 空态「清空筛选」：重置共享条件并立即触发两段重载 */
function clearAllFilters() {
  resetSharedFilters()
  bump()
}

/** 钻取：跳转日志页并带上当前区间/筛选 + 模型名（Logs 页挂载时从 URL query 恢复） */
function drillToLogs(m: string) {
  // 直接写共享筛选：日志段据此自动重载，条件与当前统计口径完全一致
  model.value = m
  syncUrlOnly()
  bump()
  emit('drill-logs')
}

// —— 数据状态 ——
const loading = ref(false)
/** 最近一次统计加载成功时间（让用户判断数据新鲜度） */
const lastLoadedAt = ref('')
const exporting = ref(false)
/** 模型排行 CSV 导出中 */
const exportingRank = ref(false)
const summary = ref<StatsSummary | null>(null)
const points = ref<SeriesPoint[]>([])

// —— 粒度/数据源自动推断（仅用于前端 UI 提示与 x 轴格式，不随请求发送） ——
/** 明细卡头显示当前维度（总览时留空，避免重复「总览」） */
const dimLabelText = computed(() => {
  if (!dimension.value) return ''
  return DIMENSION_OPTIONS.find((o) => o.value === dimension.value)?.label ?? ''
})

const spanHours = computed(() => {
  if (!range.value) return 7 * 24
  return dayjs(range.value[1]).diff(dayjs(range.value[0]), 'hour')
})
const hourMode = computed(() => spanHours.value <= 48)

/** 段头粒度提示：只讲用户关心的汇总粒度，后端实现不暴露 */
const granularityHint = computed(() => (hourMode.value ? '按小时汇总' : '按天汇总'))

/** 最近一次加载失败的原因（从未成功加载时用于空态提示） */
const loadError = ref('')

// —— URL query 同步（分享/刷新/返回保持筛选条件） ——
function qv(key: string): string {
  const v = route.query[key]
  if (Array.isArray(v)) return v[0] ?? ''
  return v ?? ''
}

/** 只恢复统计段专属键（共享条件由 useUsageFilters 统一恢复） */
function restoreFromQuery() {
  const dim = qv('dimension')
  if (DIMENSION_OPTIONS.some((o) => o.value === dim)) {
    dimension.value = dim as SeriesDimension
  }

  const cur = qv('currency')
  if ((CURRENCIES as readonly string[]).includes(cur)) {
    currency.value = cur as StatsCurrency
  }

  const m = qv('metric')
  if (['requests', 'tokens', 'cache', 'hit', 'cost'].includes(m)) {
    metric.value = m as Metric
  }

  const ro = qv('rank_order')
  if (['total_tokens', 'requests', 'cost', 'cache_read', 'errors'].includes(ro)) {
    rankOrder.value = ro as ModelRankOrder
  }

  const rl = Number.parseInt(qv('rank_limit'), 10)
  if ([10, 20, 50, 100].includes(rl)) {
    rankLimit.value = rl
  }
}

/** URL 同步：共享键由 useUsageFilters 合并写入，这里只写统计段专属键 */
function syncUrlOnly() {
  // 统计专属参数变化（币种/维度/排序）也可能在页面停留较久后才发生，写 URL 前推进滚动区间。
  refreshRollingRange(false)
  syncUrl({
    dimension: dimension.value || undefined,
    currency: currency.value,
    metric: metric.value,
    rank_order: rankOrder.value,
    rank_limit: String(rankLimit.value),
  })
}

restoreFromQuery()

// —— 展示辅助 ——
const sortedPoints = computed<SeriesPoint[]>(() =>
  [...points.value].sort((a, b) => a.bucket.localeCompare(b.bucket)),
)
const hasData = computed(() => sortedPoints.value.length > 0)
/** 首次加载（尚无任何桶）时用骨架占位；成功加载过空区间后直接显示空态 */
const chartSkeleton = computed(
  () => !hasData.value && !loadError.value && (loading.value || !lastLoadedAt.value),
)
function buildBaseQuery(): StatsQuery {
  const q: StatsQuery = { currency: currency.value }
  if (range.value) {
    q.from_ts = dayjs(range.value[0]).toISOString()
    q.to_ts = dayjs(range.value[1]).toISOString()
  } else {
    q.all = true
  }
  if (model.value) q.model = model.value
  if (keyId.value) q.key_id = keyId.value
  if (upstreamId.value) q.upstream_id = upstreamId.value
  if (statusGroup.value) q.status_group = statusGroup.value
  if (streamOpt.value) q.stream = streamOpt.value === 'true'
  if (degradedOpt.value) q.degraded = degradedOpt.value === 'true'
  return q
}

function buildSeriesQuery(): StatsQuery {
  const q = buildBaseQuery()
  const d = dimension.value
  if (d) q.dimension = d
  return q
}

let reqSeq = 0
/** 排行请求的独立竞态序号（与主查询各自计数，互不干扰） */
let rankSeq = 0

// 查询期间不清空旧数据：失败保留旧 summary/points 仅提示，空态只在从未成功加载过时出现。
// 主查询与「模型排行」彻底解耦：排行恒走明细源（长区间可能慢/503），
// 若与主查询同批 await，会让已返回的 summary/series 被整页 loading 遮罩拖住不渲染。
async function loadMain() {
  // 滚动区间（今日/近 N 天）在每次查询前推进到 now，避免页面打开久了仍查旧结束时间。
  refreshRollingRange(false)
  const my = ++reqSeq
  loading.value = true
  try {
    const [sum, ser] = await Promise.all([
      statsApi.summary(buildBaseQuery()),
      statsApi.series(buildSeriesQuery()),
    ])
    if (my !== reqSeq) return
    summary.value = sum
    points.value = ser.points
    loadError.value = ''
    lastLoadedAt.value = new Date().toISOString()
  } catch (e) {
    if (my !== reqSeq) return
    // 保留旧数据，不重置为空态
    const m = errMsg(e)
    loadError.value = m
    ElMessage.error(m)
  } finally {
    if (my === reqSeq) loading.value = false
  }
}

/** 模型排行：独立加载态与独立竞态序号；失败清空旧行（避免表头排序/区间与表内数据不符） */
async function loadRank() {
  refreshRollingRange(false)
  const my = ++rankSeq
  rankLoading.value = true
  try {
    // 排行与区间/Key/上游筛选一致（不受 dimension 影响：恒按模型聚合）
    const r = await statsApi.modelRank({
      ...buildBaseQuery(),
      order_by: rankOrder.value,
      limit: rankLimit.value,
    })
    if (my !== rankSeq) return
    rankRows.value = r.rows
    rankError.value = ''
  } catch (e) {
    if (my !== rankSeq) return
    rankRows.value = []
    rankError.value = errMsg(e)
    ElMessage.warning(`模型排行加载失败：${rankError.value}`)
  } finally {
    if (my === rankSeq) rankLoading.value = false
  }
}

/** 并发触发两路查询，互不阻塞（各自维护 loading 与错误态）；返回 Promise 供刷新按钮等待 */
function loadData(): Promise<void> {
  // 先推进滚动区间，再写 URL 与发起查询，避免 URL 记录旧结束时间。
  refreshRollingRange(false)
  syncUrlOnly()
  return Promise.all([loadMain(), loadRank()]).then(() => undefined)
}

let autoTimer: ReturnType<typeof setTimeout> | null = null
let rankTimer: ReturnType<typeof setTimeout> | null = null
/** 全局重置时由 bump 负责重载，抑制选项 watcher 的第二次请求 */
let suppressSectionReload = false

/** 清空统计段专属选项；reload=false 时由全局 bump 统一重载 */
function resetSectionOptions(reload = true) {
  if (autoTimer) clearTimeout(autoTimer)
  if (rankTimer) clearTimeout(rankTimer)
  if (!reload) suppressSectionReload = true
  dimension.value = ''
  currency.value = 'CNY'
  metric.value = 'requests'
  rankOrder.value = 'total_tokens'
  rankLimit.value = 10
  if (!reload) {
    void nextTick(() => {
      suppressSectionReload = false
    })
  }
}

// 全局「重置」：同时清空段内的维度/币种/指标（重载交给 tick 广播）
watch(resetNonce, () => resetSectionOptions(false))

// 段专属条件（币种/维度/指标）变化 → 主查询 + 排行刷新：300ms 防抖
watch([currency, dimension, metric], () => {
  if (suppressSectionReload) return
  if (autoTimer) clearTimeout(autoTimer)
  autoTimer = setTimeout(loadData, 300)
})

// 排行的排序字段/条数变化 → 只刷新排行，不重拉 summary/series（后者可能走明细 + 百分位，代价高）
watch([rankOrder, rankLimit], () => {
  if (rankTimer) clearTimeout(rankTimer)
  rankTimer = setTimeout(() => {
    syncUrlOnly()
    loadRank()
  }, 300)
})

// 共享条件变化（任一段改动）→ 两段联动重载
let lastTick = tick.value
watch(tick, () => {
  if (tick.value === lastTick) return
  lastTick = tick.value
  loadData()
})

// 滚动区间推进（今日每分钟 / 切回页面）→ 只重载数据
let lastRollingTick = rollingTick.value
watch(rollingTick, () => {
  if (rollingTick.value === lastRollingTick) return
  lastRollingTick = rollingTick.value
  loadData()
})

onMounted(() => {
  // 选项由顶部筛选条统一加载并提示失败，这里只保证名称映射可用
  ensureLoaded().catch(() => {})
  loadData()
  const anchor = chartAnchor.value
  if (!anchor || typeof IntersectionObserver === 'undefined') {
    chartVisible.value = true
    return
  }
  chartObserver = new IntersectionObserver(
    (entries) => {
      if (!entries.some((e) => e.isIntersecting)) return
      chartVisible.value = true
      chartObserver?.disconnect()
      chartObserver = null
    },
    { rootMargin: '150px' },
  )
  chartObserver.observe(anchor)
})

onBeforeUnmount(() => {
  if (autoTimer) clearTimeout(autoTimer)
  if (rankTimer) clearTimeout(rankTimer)
  autoTimer = null
  rankTimer = null
  chartObserver?.disconnect()
  chartObserver = null
})

function fmtBucket(bucket: string): string {
  const d = dayjs(bucket)
  if (!d.isValid()) return bucket
  return hourMode.value ? d.format('HH:mm') : d.format('MM-DD')
}

function fmtBucketFull(bucket: string): string {
  const d = dayjs(bucket)
  if (!d.isValid()) return bucket
  return hourMode.value ? d.format('MM-DD HH:mm') : d.format('YYYY-MM-DD')
}

const keyNameMap = computed(() => new Map(keys.value.map((k) => [k.id, k.name || k.prefix])))
const upstreamNameMap = computed(() => new Map(upstreams.value.map((u) => [u.id, u.name])))

/** 维度原始值 → 展示名：协议映射常量表；key/upstream 的 UUID 解析为名称，未知保留原值 */
function dimLabel(d: string): string {
  if (!d) return '—'
  if (dimension.value === 'protocol') return PROTOCOL_IN_LABELS[d] ?? d
  if (dimension.value === 'key') return keyNameMap.value.get(d) ?? d
  if (dimension.value === 'upstream') return upstreamNameMap.value.get(d) ?? d
  return d
}

function truncateLabel(s: string, max = 16): string {
  return s.length > max ? `${s.slice(0, max)}…` : s
}

// 仪表/图表标题
const chartTitle = computed(() => {
  const opt = DIMENSION_OPTIONS.find((o) => o.value === dimension.value)
  return `趋势 · ${opt?.label ?? '总量'}`
})

// —— 维度明细表（中文数值感知排序：模型名等含数字时稳定） ——
const detailCollator = new Intl.Collator('zh-Hans-CN', { numeric: true })

/** 明细行唯一键（桶 + 维度）：避免刷新时整表重建 */
function detailRowKey(row: { bucket: string; dimension: string }): string {
  return `${row.bucket}|${row.dimension}`
}

const detailRows = computed(() =>
  sortedPoints.value
    .map((p) => ({
      ...p,
      bucketText: fmtBucketFull(p.bucket),
      dimLabel: dimLabel(p.dimension),
    }))
    .sort((a, b) => detailCollator.compare(a.dimLabel, b.dimLabel) || a.bucket.localeCompare(b.bucket)),
)

// —— 趋势图 ——
const metricName = computed(() => {
  if (metric.value === 'tokens') return '总 Token 数（含缓存）'
  if (metric.value === 'cache') return '缓存命中 Token'
  if (metric.value === 'hit') return '缓存命中率'
  if (metric.value === 'cost') return `成本(${currency.value})`
  return '请求数'
})
/** 图表无障碍描述：指标 + 粒度 + 分组 + 数据点数 */
const chartAriaLabel = computed(
  () =>
    `用量趋势图：${metricName.value}，${granularityHint.value}` +
    `${dimension.value ? `，按${dimLabelText.value}分组` : ''}，共 ${sortedPoints.value.length} 个数据点`,
)

/** 横轴稀疏阈值与目标标签数：超过阈值才计算显式 interval（再配合 hideOverlap） */
const AXIS_LABEL_SOFT_MAX = 60
const AXIS_LABEL_TARGET = 8

/** 图表实际的时间桶数量（分组时同一桶会有多行，需按 bucket 去重） */
const bucketCount = computed(() =>
  dimension.value
    ? new Set(sortedPoints.value.map((p) => p.bucket)).size
    : sortedPoints.value.length,
)
/** 长区间（如近一年）：横轴标签已做稀疏处理，口径注里说明一句 */
const axisThinned = computed(() => bucketCount.value > AXIS_LABEL_SOFT_MAX)

/** 当前指标的数值（请求/总Token/缓存命中/命中率/成本），null 表示无值 */
function metricValue(p: SeriesPoint): number | null {
  if (metric.value === 'tokens') return totalTokensOf(p)
  if (metric.value === 'cache') return p.cache_read_tokens ?? 0
  if (metric.value === 'hit') return hitRateOf(p)
  if (metric.value === 'cost') return p.cost_display != null ? Number(p.cost_display) : null
  return p.requests
}

/** 指标值格式化：命中率百分比、成本货币千分位、计数千分位（tooltip / 图例共用） */
function fmtMetricValue(v: unknown): string {
  if (v === null || v === undefined || v === '') return '-'
  const n = Number(v)
  if (!Number.isFinite(n)) return String(v)
  if (metric.value === 'hit') return fmtPct(n)
  if (metric.value === 'cost') return fmtMoney(n)
  // Token 类指标统一 M/T 单位，与表格/KPI 卡同口径
  if (metric.value === 'tokens' || metric.value === 'cache') return fmtTokens(n)
  return fmtInt(n)
}

/** 坐标轴数字：命中率百分比、成本货币格式，其余大数缩写 + 千分位 */
function fmtAxisValue(n: number): string {
  if (metric.value === 'hit') return `${(n * 100).toFixed(0)}%`
  if (metric.value === 'cost') return fmtMoney(n)
  if (metric.value === 'tokens' || metric.value === 'cache') return fmtTokens(n)
  return n.toLocaleString('zh-CN')
}

interface TooltipParam {
  axisValueLabel?: string | number
  name?: string
  marker?: string
  seriesName?: string
  value?: unknown
}

/** HTML 转义：tooltip 是 innerHTML 渲染，模型名等展示值可能来自用户输入。 */
function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => {
    switch (c) {
      case '&': return '&amp;'
      case '<': return '&lt;'
      case '>': return '&gt;'
      case '"': return '&quot;'
      default: return '&#39;'
    }
  })
}

/** 自定义 tooltip：请求数/Token 千分位、成本货币格式 */
function axisTooltip(params: unknown): string {
  const list = (Array.isArray(params) ? params : [params]) as TooltipParam[]
  const head = list.find((p) => p.axisValueLabel !== undefined)?.axisValueLabel
  const title = head !== undefined && head !== null ? escapeHtml(String(head)) : ''
  const rows: string[] = []
  for (const it of list) {
    const v = it.value
    if (v === null || v === undefined) continue
    const marker = it.marker ?? ''
    const name = escapeHtml(it.seriesName ?? '')
    const value = escapeHtml(fmtMetricValue(v))
    rows.push(`${marker}${name}<span style="float:right;margin-left:16px">${value}</span>`)
  }
  const body = rows.join('<br/>')
  if (!body) return title
  return title ? `${title}<br/>${body}` : body
}

const grid = { left: 10, right: 24, top: 40, bottom: 10, containLabel: true }

/** tooltip 外形统一（圆角 10、内边距 8/12）；配色由 EChart 统一注入主题色 */
const TOOLTIP_BASE = { trigger: 'axis' as const, borderRadius: 10, padding: [8, 12], confine: true }

const chartOption = computed<EChartsOption>(() => {
  const pts = sortedPoints.value
  const labels = pts.map((p) => fmtBucket(p.bucket))
  // 主题 / 主题色切换时重算系列色（canvas 不解析 CSS 变量，必须取实际色值）
  void themeResolved.value
  void accentColor.value
  // 指标语义色：与统计卡同一份 token（--nx-chart-metric-*），同一指标全局同色
  const chartTheme = readChartTheme()
  const metricColor = chartTheme.metric

  // 单指标语义：每个 metric 只画自身序列；单轴即可，双轴仅未来出现双单位序列时才引入。
  const axisLabel = {
    formatter: (n: number) => fmtAxisValue(n),
  }
  /** 命中率固定 0–100% 纵轴：避免自动缩放把 99.9% 与 100% 的差放大成悬崖 */
  const yRange = metric.value === 'hit' ? { min: 0, max: 1 } : {}
  /**
   * 横轴标签：桶数量多（如近一年 365 个）时按目标 ~8 个标签计算 interval，
   * 再配合 hideOverlap 让窄屏也能自动隐藏重叠标签（tooltip / 明细表仍是全量）。
   */
  const xAxisLabelOf = (count: number) => ({
    interval: count > AXIS_LABEL_SOFT_MAX ? Math.ceil(count / AXIS_LABEL_TARGET) : 0,
    hideOverlap: true,
  })

  if (!dimension.value) {
    let seriesName: string
    let seriesType: 'bar' | 'line'
    let data: (number | null)[]
    if (metric.value === 'requests') {
      seriesName = '请求数'
      seriesType = 'bar'
      data = pts.map((p) => p.requests)
    } else if (metric.value === 'tokens') {
      seriesName = '总 Token 数（含缓存）'
      seriesType = 'line'
      data = pts.map(totalTokensOf)
    } else if (metric.value === 'cache') {
      seriesName = '缓存命中 Token'
      seriesType = 'line'
      data = pts.map((p) => p.cache_read_tokens ?? 0)
    } else if (metric.value === 'hit') {
      // 命中率：单轴百分比（0–1 数值 + 轴/tooltip 百分比格式化），不引双轴
      seriesName = '缓存命中率'
      seriesType = 'line'
      data = pts.map(hitRateOf)
    } else {
      seriesName = `成本(${currency.value})`
      seriesType = 'line'
      data = pts.map((p) => (p.cost_display != null ? Number(p.cost_display) : null))
    }
    const color = metricColor[metric.value]
    return {
      animation: !prefersReducedMotion(),
      tooltip: { ...TOOLTIP_BASE, formatter: axisTooltip },
      legend: { data: [seriesName], top: 8 },
      grid,
      xAxis: {
        type: 'category',
        boundaryGap: seriesType === 'bar',
        data: labels,
        axisLabel: xAxisLabelOf(labels.length),
      },
      yAxis: { type: 'value', axisLabel, ...yRange },
      series: [
        seriesType === 'bar'
          ? {
              name: seriesName,
              type: 'bar',
              barMaxWidth: 48,
              itemStyle: { color, borderRadius: [4, 4, 0, 0] },
              data,
            }
          : {
              name: seriesName,
              type: 'line',
              smooth: true,
              // 无数据的桶保持断点：不要用直线跨过空桶（命中率尤甚，会画出不存在的 100%）
              connectNulls: false,
              lineStyle: { color, width: 2 },
              itemStyle: { color },
              areaStyle: { color, opacity: 0.1 },
              data,
            },
      ],
    }
  }

  // 分组：按维度聚合，取请求数 Top 8，当前指标单独成线
  // 维度分组返回的是 (bucket × dimension) 逐行展开：labels 必须先按 bucket 去重，
  // 否则同一时间点渲染 N 次且各线数据错位。
  const buckets = [...new Set(pts.map((p) => p.bucket))]
  const dimLabels = buckets.map(fmtBucket)

  const totals = new Map<string, number>()
  for (const p of pts) totals.set(p.dimension, (totals.get(p.dimension) ?? 0) + p.requests)
  const topDims = [...totals.entries()]
    .sort((a, b) => b[1] - a[1])
    .slice(0, 8)
    .map(([raw]) => ({ raw, label: dimLabel(raw) }))

  const series = topDims.map(({ raw, label }) => {
    const byBuck = new Map<string, number | null>()
    for (const p of pts) {
      if (p.dimension !== raw) continue
      byBuck.set(p.bucket, metricValue(p))
    }
    return {
      name: label,
      type: 'line' as const,
      smooth: true,
      // 某维度在该桶无数据时断开，避免跨空桶拉直线造成误读
      connectNulls: false,
      data: buckets.map((b) => byBuck.get(b) ?? null),
    }
  })

  return {
    animation: !prefersReducedMotion(),
    tooltip: { ...TOOLTIP_BASE, formatter: axisTooltip },
    legend: {
      type: 'scroll',
      data: topDims.map((d) => d.label),
      formatter: (name: string) => truncateLabel(name, isMobile.value ? 14 : 20),
      top: 8,
      left: isMobile.value ? 0 : 'center',
      right: isMobile.value ? 0 : undefined,
      itemWidth: isMobile.value ? 12 : 25,
      itemHeight: isMobile.value ? 8 : 14,
      itemGap: isMobile.value ? 8 : 10,
      textStyle: {
        color: chartTheme.axis,
        fontSize: isMobile.value ? 11 : 12,
      },
      pageIconColor: chartTheme.palette[0],
      pageIconInactiveColor: chartTheme.split,
      pageIconSize: 12,
      pageTextStyle: { color: chartTheme.axis, fontSize: 10 },
    },
    grid,
    xAxis: {
      type: 'category',
      boundaryGap: false,
      data: dimLabels,
      axisLabel: xAxisLabelOf(dimLabels.length),
    },
    // 手机端图例占据顶部空间，隐藏纵轴名避免与图例重叠（指标选择器已标明当前指标）
    yAxis: { type: 'value', name: isMobile.value ? undefined : metricName.value, axisLabel, ...yRange },
    series,
  }
})

// —— CSV 导出 ——
function csvCell(v: unknown): string {
  if (v === null || v === undefined) return '""'
  let s = String(v)
  // 公式注入中和（CWE-1236）：= + - @ 及制表符开头前置单引号
  if (/^[=+\-@\t\r]/.test(s)) s = `'${s}`
  return `"${s.replace(/"/g, '""')}"`
}

/** 导出文件名：stats_起止日期_币种.csv */
function statsCsvFilename(): string {
  const fmt = 'YYYYMMDD'
  const f = range.value ? dayjs(range.value[0]).format(fmt) : dayjs().format(fmt)
  const t = range.value ? dayjs(range.value[1]).format(fmt) : dayjs().format(fmt)
  return `stats_${f}_${t}_${currency.value}.csv`
}

async function exportCsv() {
  refreshRollingRange(false)
  exporting.value = true
  try {
    const header = [
      'bucket',
      'dimension',
      'requests',
      'errors',
      'prompt_tokens',
      'completion_tokens',
      'cache_read_tokens',
      'cache_write_tokens',
      'total_tokens',
      'cache_hit_rate',
      'cost_display',
    ]
    const lines = ['# nextapi stats（总 Token 含缓存读/写；命中率=cache_read/(prompt+cache_read+cache_write)）', header.map(csvCell).join(',')]
    for (const p of sortedPoints.value) {
      const hit = hitRateOf(p)
      lines.push(
        [
          p.bucket,
          dimLabel(p.dimension),
          p.requests,
          p.errors,
          p.prompt_tokens ?? '',
          p.completion_tokens ?? '',
          p.cache_read_tokens ?? '',
          p.cache_write_tokens ?? '',
          totalTokensOf(p),
          hit === null ? '' : hit.toFixed(6),
          p.cost_display ?? '',
        ]
          .map(csvCell)
          .join(','),
      )
    }
    const blob = new Blob(['\ufeff' + lines.join('\n')], { type: 'text/csv;charset=utf-8' })
    const filename = statsCsvFilename()
    downloadBlob(blob, filename)
    ElMessage.success(`已导出 ${filename}`)
  } catch (e) {
    ElMessage.error(`导出失败：${errMsg(e)}`)
  } finally {
    exporting.value = false
  }
}

/** 导出模型排行 CSV（与页面排行表列一致） */
async function exportRankCsv() {
  exportingRank.value = true
  try {
    const header = [
      'model',
      'requests',
      'errors',
      'prompt_tokens',
      'completion_tokens',
      'cache_read_tokens',
      'cache_write_tokens',
      'total_tokens',
      'cache_hit_rate',
      'avg_latency_ms',
      'cost_display',
    ]
    const lines = [
      `# nextapi stats model-rank（order_by=${rankOrder.value}, top ${rankLimit.value}）`,
      header.map(csvCell).join(','),
    ]
    for (const r of rankRows.value) {
      lines.push(
        [
          r.model,
          r.requests,
          r.errors,
          r.prompt_tokens,
          r.completion_tokens,
          r.cache_read_tokens,
          r.cache_write_tokens,
          r.total_tokens,
          r.cache_hit_rate === null ? '' : r.cache_hit_rate.toFixed(6),
          r.avg_latency_ms ?? '',
          r.cost_display ?? '',
        ]
          .map(csvCell)
          .join(','),
      )
    }
    const blob = new Blob(['\ufeff' + lines.join('\n')], { type: 'text/csv;charset=utf-8' })
    const filename = statsCsvFilename().replace(/^stats_/, 'stats_models_')
    downloadBlob(blob, filename)
    ElMessage.success(`已导出 ${filename}`)
  } catch (e) {
    ElMessage.error(`导出失败：${errMsg(e)}`)
  } finally {
    exportingRank.value = false
  }
}
// 供 /usage 页头「刷新全部」调用
// 「刷新全部」直接重载数据，不走 bump（否则日志段会被广播多刷一次）
defineExpose({ refresh: loadData })
</script>

<style scoped>
.view-options {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  flex-wrap: wrap;
  margin-bottom: var(--nx-space-3);
}
.view-options .hint {
  margin-right: var(--nx-space-1);
}
.stale-alert {
  margin-bottom: var(--nx-space-3);
}
@media (max-width: 839px) {
  /* 段头操作：图标按钮去掉边框，避免两个方块悬在标题右侧 */
  .overview-head-actions {
    gap: 4px;
  }
  .overview-head-actions :deep(.el-button.is-text) {
    padding: 8px;
  }
  .overview-head-actions :deep(.el-button + .el-button) {
    margin-left: 0;
  }
  /* 统计选项：标签隐藏，分组与币种并成一行 */
  .view-options {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 92px;
    gap: var(--nx-space-2);
    align-items: center;
    margin-bottom: var(--nx-space-3);
  }
  .view-options .hint {
    display: none;
  }
  .view-options > .el-button {
    grid-column: 1 / -1;
    justify-self: start;
  }
}
.granularity-hint {
  margin-top: var(--nx-space-3);
}

.chart-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--nx-space-3);
  flex-wrap: wrap;
}

.metric-switch {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--nx-space-2);
}

.metric-note {
  margin-top: var(--nx-space-3);
  overflow-wrap: anywhere;
}
.metric-updated {
  display: none;
}
@media (max-width: 839px) {
  .metric-updated {
    display: inline;
  }
}



.dim-time {
  display: block;
  font-size: var(--nx-font-caption);
}

.rank-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--nx-space-3);
  flex-wrap: wrap;
}

/* 模型名：单行省略（长模型名不再被硬切），完整名称走 title 原生提示 */
.model-link {
  display: block;
  max-width: 100%;
  padding: 0;
  border: 0;
  background: none;
  color: var(--nx-accent);
  font: inherit;
  text-align: left;
  cursor: pointer;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.model-link:hover {
  text-decoration: underline;
}
.model-link:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: 2px;
}

/* 未计价条目：成本后的轻量计数标记 */
.cost-na {
  display: inline-block;
  margin-left: var(--nx-space-1);
  padding: 0 var(--nx-space-1);
  border-radius: var(--nx-radius-sm);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
  color: var(--nx-text-3);
  background: var(--nx-subtle);
  cursor: help;
}

/* 列选择器 */
.rank-col-picker {
  display: flex;
  flex-direction: column;
  gap: var(--nx-space-2);
}

.rank-col-picker__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--nx-space-2);
  color: var(--nx-text);
  font-size: var(--nx-font-small);
  font-weight: 600;
}

.rank-col-picker__list {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 0 var(--nx-space-2);
}

.rank-col-picker__list :deep(.el-checkbox) {
  margin-right: 0;
  height: var(--el-component-size-small);
}

/* 手机：列选择项也是触控目标，统一 40px 行高（--nx-touch） */
@media (max-width: 839px) {
  .rank-col-picker__list :deep(.el-checkbox) {
    height: var(--nx-touch);
  }
}

.rank-col-picker .hint {
  margin: 0;
  font-size: var(--nx-font-caption);
}

.rank-actions {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  flex-wrap: wrap;
}

@media (max-width: 839px) {
  /* 手机：指标切换改下拉并保证 ≥40px 触控高度（原 5px 8px 的按钮组点不中） */
  .metric-switch {
    width: 100%;
  }
  .metric-select {
    width: 100%;
  }
  .metric-select :deep(.el-select__wrapper) {
    min-height: var(--nx-touch);
  }
  /* 万一仍渲染按钮组（如断点切换瞬间），内边距也提到 40px 触控高度 */
  .metric-switch :deep(.el-radio-button__inner) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-height: var(--nx-touch);
    padding: 0 var(--nx-space-3);
  }
}

/* ---------- 排版：设置区降级 + 明细/排行并排 ---------- */
.card-head-line {
  display: flex;
  align-items: baseline;
  gap: var(--nx-space-2);
  flex-wrap: wrap;
}

.stats-split {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: var(--nx-space-4);
  margin-bottom: var(--nx-space-4);
}
.stats-split > .section-card {
  margin-bottom: 0;
  min-width: 0;
}
/* 宽屏才并排：明细 2/3 + 排行 1/3，窄屏保持纵向 */
@media (min-width: 1401px) {
  .stats-split {
    grid-template-columns: minmax(0, 2fr) minmax(0, 1fr);
    align-items: start;
  }
}


/* 并排容器：无维度明细时单列 */
.stats-split.is-single {
  grid-template-columns: minmax(0, 1fr);
}

/* 排行卡头：并排后宽度有限，控件收紧 */
.rank-header {
  flex-wrap: wrap;
  gap: var(--nx-space-2);
}
.rank-actions {
  gap: var(--nx-space-1);
}
.rank-sort {
  width: 116px;
}
.rank-limit {
  width: 84px;
}

/* 表尾：行数与口径 */
.table-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--nx-space-2);
  margin-top: var(--nx-space-2);
  padding-top: var(--nx-space-2);
  border-top: 1px solid var(--nx-border-subtle);
}
@media (max-width: 599px) {
  .table-foot .hint:last-child {
    flex-basis: 100%;
  }
  .stats-split :deep(.el-table__cell .cell) {
    padding-left: 8px;
    padding-right: 8px;
  }
}

/* 指标切换：窄屏允许换行，避免最后一个指标被裁掉 */
.metric-switch {
  max-width: 100%;
}


/* 窄屏覆盖必须放在基础规则之后，才能盖住固定宽度与单行省略 */
@media (max-width: 839px) {
  .rank-header {
    align-items: flex-start;
  }
  .rank-actions {
    width: 100%;
    row-gap: var(--nx-space-2);
  }
  .rank-sort {
    flex: 1 1 auto;
    width: auto;
  }
  .rank-limit {
    flex: 0 0 84px;
    width: 84px;
  }
  .metric-switch :deep(.el-radio-group) {
    flex-wrap: wrap;
    width: 100%;
  }
  .model-link {
    overflow: visible;
    text-overflow: clip;
    white-space: normal;
    word-break: break-all;
    line-height: 1.35;
  }
}

</style>
