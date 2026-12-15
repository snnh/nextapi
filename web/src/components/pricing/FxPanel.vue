<template>
  <div class="fx-panel" v-loading="loading">
    <el-alert
      type="info"
      :closable="false"
      show-icon
      title="汇率说明"
      style="margin-bottom: 16px"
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
          <span class="hint">输入框留空 = 该方向不修改；均需 &gt; 0</span>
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
          placeholder="输入汇率数值"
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
          placeholder="输入汇率数值"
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
      <div v-if="showCards" class="fx-cards">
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
import { onMounted, ref } from 'vue'
import { ElMessage } from 'element-plus'
import { RefreshRight } from '@element-plus/icons-vue'
import { fxApi } from '@/api'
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
const usdCny = ref<number | null>(null)
const cnyUsd = ref<number | null>(null)
const saving = ref(false)
const refreshing = ref(false)

async function load() {
  loading.value = true
  try {
    fxRows.value = await fxApi.list()
    const usd = fxRows.value.find((r) => r.currency_from === 'USD' && r.currency_to === 'CNY')
    const cny = fxRows.value.find((r) => r.currency_from === 'CNY' && r.currency_to === 'USD')
    usdCny.value = usd ? Number(usd.rate) : null
    cnyUsd.value = cny ? Number(cny.rate) : null
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    loading.value = false
  }
}

onMounted(load)

async function saveManual() {
  const items: { from: string; to: string; rate: number }[] = []
  if (usdCny.value && usdCny.value > 0) {
    items.push({ from: 'USD', to: 'CNY', rate: usdCny.value })
  }
  if (cnyUsd.value && cnyUsd.value > 0) {
    items.push({ from: 'CNY', to: 'USD', rate: cnyUsd.value })
  }
  if (!items.length) {
    ElMessage.warning('请至少填写一个方向（且需大于 0）')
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
  color: var(--el-text-color-primary);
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
  padding: 12px 14px;
  border: 1px solid var(--nx-border);
  border-radius: var(--nx-radius-lg);
  background: var(--nx-surface);
}
.fx-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.fx-card-rate {
  margin-top: 4px;
  color: var(--nx-text);
  font-size: 20px;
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
