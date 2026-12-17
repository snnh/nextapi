<template>
  <div class="fx-panel" v-loading="loading">
    <el-alert
      type="info"
      :closable="false"
      show-icon
      title="汇率说明"
      class="mb-4"
    >
      <template #default>
        <div class="hint">
          同一币对优先使用手动汇率，未设置时使用自动汇率。自动汇率超过有效期（运行参数
          <span class="mono">fx_stale_max_minutes</span>，默认 600 分钟）会标记为「已过期」，不再参与换算。
          可在下方手动设置 USD→CNY 与 CNY→USD 汇率。
        </div>
      </template>
    </el-alert>

    <el-card shadow="never" class="fx-manual">
      <template #header>
        <div class="card-title">
          <span>手动设定汇率</span>
          <span class="hint">输入框默认留空，占位符显示当前生效汇率；只提交你填写（修改）的方向</span>
        </div>
      </template>
      <div class="manual-row">
        <span class="manual-pair">USD → CNY</span>
        <el-input-number
          class="w-220"
          v-model="usdCny"
          :min="0"
          :precision="6"
          :controls="false"
          aria-label="USD 到 CNY 手动汇率"
          :placeholder="usdCnyPlaceholder"
        />
      </div>
      <div class="manual-row">
        <span class="manual-pair">CNY → USD</span>
        <el-input-number
          class="w-220"
          v-model="cnyUsd"
          :min="0"
          :precision="6"
          :controls="false"
          aria-label="CNY 到 USD 手动汇率"
          :placeholder="cnyUsdPlaceholder"
        />
      </div>
      <div class="manual-actions">
        <el-button type="primary" :loading="saving" @click="saveManual">保存</el-button>
        <el-button :icon="RefreshRight" :loading="refreshing" @click="refreshAuto">立即刷新自动汇率</el-button>
      </div>
    </el-card>

    <el-card shadow="never" class="section-card">
      <template #header>
        <div class="card-title">
          <span>汇率列表</span>
          <ListViewToggle v-model="listView" class="fx-view-toggle" />
        </div>
      </template>
      <ErrorState
        v-if="listError"
        :message="`汇率列表加载失败：${listError}`"
        @retry="load"
      />
      <div v-else-if="showCards" class="fx-cards">
        <article v-for="row in fxRows" :key="`${row.currency_from}-${row.currency_to}`" class="fx-card">
          <div class="fx-card-head">
            <span class="mono">{{ row.currency_from }} → {{ row.currency_to }}</span>
            <el-tag :type="row.stale ? 'danger' : 'success'" size="small" effect="plain">
              {{ row.stale ? '已过期' : '有效' }}
            </el-tag>
          </div>
          <div class="fx-card-rate mono">{{ fmtMoney(row.rate) }}</div>
          <div class="fx-card-meta hint">
            <span>{{ row.source === 'manual' ? '手动' : '自动' }}</span>
            <span>拉取 {{ fmtTime(row.fetched_at) }}</span>
            <span>更新 {{ fmtTime(row.updated_at) }}</span>
          </div>
        </article>
        <div v-if="!fxRows.length" class="hint">暂无汇率数据</div>
      </div>
      <el-table v-else :data="fxRows" empty-text="暂无汇率数据" size="small">
        <el-table-column label="币对" :min-width="isMobile ? 90 : 140">
          <template #default="{ row }">{{ row.currency_from }} → {{ row.currency_to }}</template>
        </el-table-column>
        <el-table-column label="汇率" :min-width="isMobile ? 90 : 140" align="right">
          <template #default="{ row }">
            <span class="mono">{{ fmtMoney(row.rate) }}</span>
          </template>
        </el-table-column>
        <el-table-column v-if="!isMobile" label="来源" width="90" align="center">
          <template #default="{ row }">
            <el-tag :type="row.source === 'manual' ? 'primary' : 'success'" size="small" effect="plain">
              {{ row.source === 'manual' ? '手动' : '自动' }}
            </el-tag>
          </template>
        </el-table-column>
        <el-table-column v-if="!isMobile" label="拉取时间" min-width="170">
          <template #default="{ row }">{{ fmtTime(row.fetched_at) }}</template>
        </el-table-column>
        <el-table-column label="状态" :width="isMobile ? 64 : 100" align="center">
          <template #default="{ row }">
            <el-tag effect="plain" v-if="row.stale" type="danger" size="small">已过期</el-tag>
            <el-tag v-else type="success" size="small" effect="plain">有效</el-tag>
          </template>
        </el-table-column>
        <el-table-column v-if="!isMobile" label="更新时间" min-width="170">
          <template #default="{ row }">{{ fmtTime(row.updated_at) }}</template>
        </el-table-column>
      </el-table>
    </el-card>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { ElMessage } from 'element-plus'
import { RefreshRight } from '@element-plus/icons-vue'
import { fxApi } from '@/api'
import ErrorState from '@/components/common/ErrorState.vue'
import ListViewToggle from '@/components/common/ListViewToggle.vue'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { useListView } from '@/composables/useListView'
import { errMsg } from '@/api/http'
import { fmtMoney, fmtTime } from '@/utils/format'
import type { FxRow } from '@/api/types'

const loading = ref(false)
const { isMobile } = useBreakpoint()
const { viewMode: listView, isCard: showCards } = useListView('fx')
const fxRows = ref<FxRow[]>([])
/** 加载失败原因：非空时渲染 ErrorState（带重试），避免落到「暂无汇率数据」空态 */
const listError = ref('')
// 手动汇率输入框：默认留空（不强行回填当前值），占位符展示当前生效汇率，
// 提交时只发送用户实际填写的方向，未填写的方向保持服务端原值不变。
const usdCny = ref<number | null>(null)
const cnyUsd = ref<number | null>(null)
const usdCnyCurrent = ref<string>('')
const cnyUsdCurrent = ref<string>('')
const usdCnyPlaceholder = computed(() =>
  usdCnyCurrent.value ? `当前 ${usdCnyCurrent.value}，留空则不修改` : '输入汇率数值（留空则不修改）',
)
const cnyUsdPlaceholder = computed(() =>
  cnyUsdCurrent.value ? `当前 ${cnyUsdCurrent.value}，留空则不修改` : '输入汇率数值（留空则不修改）',
)
const saving = ref(false)
const refreshing = ref(false)
/** 加载序号：并发刷新时丢弃过期响应 */
let loadSeq = 0

async function load() {
  const seq = ++loadSeq
  loading.value = true
  try {
    const rows = await fxApi.list()
    if (seq !== loadSeq) return
    fxRows.value = rows
    listError.value = ''
    const usd = rows.find((r) => r.currency_from === 'USD' && r.currency_to === 'CNY')
    const cny = rows.find((r) => r.currency_from === 'CNY' && r.currency_to === 'USD')
    usdCnyCurrent.value = usd ? fmtMoney(usd.rate) : ''
    cnyUsdCurrent.value = cny ? fmtMoney(cny.rate) : ''
    // 重新载入后清空用户输入，保证「填了才会提交」的语义
    usdCny.value = null
    cnyUsd.value = null
  } catch (e) {
    if (seq !== loadSeq) return
    listError.value = errMsg(e)
    ElMessage.error(errMsg(e))
  } finally {
    if (seq === loadSeq) loading.value = false
  }
}

onMounted(load)

async function saveManual() {
  // 只提交用户填写的方向：未填写的方向不进入 items，服务端保持原值
  const items: { from: string; to: string; rate: number }[] = []
  if (usdCny.value !== null && usdCny.value !== undefined) {
    if (!(usdCny.value > 0)) {
      ElMessage.warning('USD → CNY 需为大于 0 的数值，或留空表示不修改')
      return
    }
    items.push({ from: 'USD', to: 'CNY', rate: usdCny.value })
  }
  if (cnyUsd.value !== null && cnyUsd.value !== undefined) {
    if (!(cnyUsd.value > 0)) {
      ElMessage.warning('CNY → USD 需为大于 0 的数值，或留空表示不修改')
      return
    }
    items.push({ from: 'CNY', to: 'USD', rate: cnyUsd.value })
  }
  if (!items.length) {
    ElMessage.warning('请至少填写一个方向（留空的方向不会被修改）')
    return
  }
  saving.value = true
  try {
    const r = await fxApi.put(items)
    ElMessage.success(`已保存 ${r.updated} 条`)
    await load()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    saving.value = false
  }
}

async function refreshAuto() {
  refreshing.value = true
  try {
    const r = await fxApi.refresh()
    ElMessage.success(`已更新 ${r.report.updated} 对`)
    if (r.report.pairs.length) {
      ElMessage.info(`涉及币对：${r.report.pairs.join(', ')}`)
    }
    await load()
  } catch (e) {
    // 502 时后端保留旧汇率（联网失败降级），仅提示错误
    ElMessage.error(errMsg(e))
  } finally {
    refreshing.value = false
  }
}
</script>

<style scoped>
.manual-row {
  display: flex;
  align-items: center;
  gap: 16px;
  margin-bottom: 12px;
}
.manual-pair {
  font-size: var(--nx-font-small);
  font-weight: 600;
  color: var(--nx-text);
  width: 110px;
}
.manual-actions {
  display: flex;
  gap: 12px;
  margin-top: 6px;
}

.fx-cards {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.fx-card {
  padding: var(--nx-space-3) var(--nx-space-4);
  border: 1px solid var(--nx-card-subtle-border);
  border-radius: var(--nx-radius-md);
  background: var(--nx-card-subtle-bg);
}
.fx-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.fx-card-rate {
  margin-top: var(--nx-space-1);
  color: var(--nx-text);
  font-size: var(--nx-font-lg);
  font-weight: 600;
  line-height: 1.3;
}
.fx-card-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 12px;
  margin-top: 4px;
}

.fx-view-toggle {
  margin-left: auto;
}

@media (min-width: 1100px) {
  .fx-cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(360px, 1fr));
    align-items: start;
  }
}
</style>
