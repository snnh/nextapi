<template>
  <el-dialog
    v-model="visible"
    title="按模型定价"
    class="dlg-wide long-form model-price-dialog"
    :close-on-click-modal="false"
    destroy-on-close
    top="4vh"
    :before-close="dirtyGuard.confirmClose"
  >
    <el-form ref="formRef" label-position="top" :model="formModel" :rules="rules" @submit.prevent>
      <div class="head-grid">
        <el-form-item label="上游" prop="upstreamId">
          <el-select class="w-full" v-model="upstreamId" filterable placeholder="请选择上游" @change="onPairChange(true)">
            <el-option v-for="u in upstreams" :key="u.id" :value="u.id" :label="u.name" />
          </el-select>
        </el-form-item>
        <el-form-item label="模型 ID" prop="modelId">
          <el-input v-model="modelId" placeholder="如 gpt-4o / gemini-2.0-flash" clearable @blur="onPairChange(true)">
            <template #suffix>
              <el-icon v-if="existingLoading" class="spin-icon"><Loading /></el-icon>
            </template>
          </el-input>
        </el-form-item>
        <el-form-item label="币种">
          <el-radio-group v-model="currency">
            <el-radio-button v-for="c in CURRENCIES" :key="c" :value="c">{{ c }}</el-radio-button>
          </el-radio-group>
        </el-form-item>
        <el-form-item label="上下文基准">
          <el-select class="w-full" v-model="contextBasis">
            <el-option value="prompt_tokens" label="按 prompt_tokens（仅输入）" />
            <el-option value="total_tokens" label="按 total_tokens（输入+输出）" />
          </el-select>
        </el-form-item>
      </div>

      <!-- 参考建议：一键填充全部单位 -->
      <div v-if="suggestGroups.length" class="suggest-bar">
        <span class="hint">参考其他上游的定价：</span>
        <el-dropdown v-for="g in suggestGroups" :key="g.upstream_id" trigger="click" @command="(cmd: string) => adoptGroup(g, cmd)">
          <el-button size="small" plain>
            {{ g.upstream_name }}
            <el-tag v-if="g.upstream_id !== upstreamId" size="small" type="warning" effect="plain" class="tag-gap">其他上游</el-tag>
          </el-button>
          <template #dropdown>
            <el-dropdown-menu>
              <el-dropdown-item v-for="r in g.rules" :key="r.id" :command="r.unit">
                {{ UNIT_LABEL(r.unit) }} · {{ fmtMoney(r.base_price) }} {{ r.currency }}
                <span v-if="r.segments?.length">（{{ r.segments.length }} 段）</span>
              </el-dropdown-item>
              <el-dropdown-item divided command="__all__">采用全部单位</el-dropdown-item>
            </el-dropdown-menu>
          </template>
        </el-dropdown>
      </div>

      <el-alert
        type="info"
        :closable="false"
        show-icon
        title="在这里一次配置同一模型的四类 token 价格：勾选即创建或更新，取消勾选即删除。图片、视频等按规格计价，请使用「高级规则」。"
        class="mb-4"
      />

      <!-- 四种 token 计价单位卡片 -->
      <div class="unit-grid">
        <div
          v-for="u in units"
          :key="u.unit"
          class="unit-card"
          :class="{ off: !u.enabled, 'has-error': !!unitErrors[u.unit] }"
          :data-unit="u.unit"
        >
          <div class="unit-head">
            <span class="unit-title">{{ UNIT_LABEL(u.unit) }}</span>
            <el-switch v-model="u.enabled" :aria-label="`按${UNIT_LABEL(u.unit)}计价`" />
          </div>
          <div v-if="u.enabled" class="unit-body">
            <div v-if="unitErrors[u.unit]" class="unit-error" role="alert">{{ unitErrors[u.unit] }}</div>
            <div class="unit-row">
              <span class="unit-label">单价</span>
              <el-input-number
                class="w-200"
                v-model="u.base_price"
                :min="0"
                :precision="10"
                :controls="false"
                placeholder="必填"
                @change="clearUnitError(u.unit)"
              />
              <span class="hint">每 1M token（{{ currency }}）</span>
            </div>
            <el-collapse class="unit-segs">
              <el-collapse-item name="segs">
                <template #title>
                  <span class="segs-title">分段计价{{ u.segments.length ? `（${u.segments.length} 段）` : '（可选）' }}</span>
                </template>
                <SegmentsEditor v-model="u.segments" :unit="u.unit" />
              </el-collapse-item>
            </el-collapse>
          </div>
          <div v-else class="unit-off hint">
            {{ u.existingId ? '不计价（保存后删除该单位规则）' : '不计价' }}
          </div>
        </div>
      </div>
    </el-form>

    <template #footer>
      <el-button @click="onCancel">取消</el-button>
      <el-button type="primary" :loading="saving" @click="submit">保存</el-button>
    </template>
  </el-dialog>
</template>

<script setup lang="ts">
import { scrollBehavior } from '@/utils/scroll'
import { computed, nextTick, reactive, ref } from 'vue'
import { ElMessage, type FormInstance, type FormRules } from 'element-plus'
import { Loading } from '@element-plus/icons-vue'
import { pricingApi } from '@/api'
import { errMsg } from '@/api/http'
import { useDirtyGuard } from '@/composables/useDirtyGuard'
import { CURRENCIES, UNIT_LABEL } from '@/utils/consts'
import { fmtMoney } from '@/utils/format'
import { confirmDanger } from '@/utils/confirm'
import type { PriceRuleIn, PriceUnit, StatsCurrency, SuggestGroup, UpstreamOut } from '@/api/types'
import SegmentsEditor from './SegmentsEditor.vue'
import { numToDecimal, priceToSegForm, segToPrice, type SegmentForm } from './types'

interface UnitState {
  unit: PriceUnit
  enabled: boolean
  base_price: number | null
  segments: SegmentForm[]
  /** 已存在的规则 id（提交时据此 update/delete） */
  existingId: string | null
}

const TOKEN_UNITS: PriceUnit[] = ['token_in', 'token_out', 'token_cache_write', 'token_cache_read']

defineProps<{ upstreams: UpstreamOut[] }>()
const emit = defineEmits<{ (e: 'saved'): void }>()

const visible = ref(false)
const saving = ref(false)
const upstreamId = ref('')
const modelId = ref('')
const currency = ref<StatsCurrency>('CNY')
const contextBasis = ref('prompt_tokens')
const suggestGroups = ref<SuggestGroup[]>([])
const formRef = ref<FormInstance>()

/** 表单校验模型：上游与模型 ID 必填，错误在字段下方行内提示 */
const formModel = computed(() => ({ upstreamId: upstreamId.value, modelId: modelId.value }))
const rules: FormRules = {
  upstreamId: [{ required: true, message: '请选择上游', trigger: 'change' }],
  modelId: [{ required: true, message: '请输入模型 ID', trigger: 'blur' }],
}
/** 各计价单位的行内错误（启用但单价缺失/≤0） */
const unitErrors = reactive<Partial<Record<PriceUnit, string>>>({})

function clearUnitError(unit: PriceUnit) {
  unitErrors[unit] = ''
}
function clearAllUnitErrors() {
  for (const u of TOKEN_UNITS) unitErrors[u] = ''
}

function blankUnits(): UnitState[] {
  return TOKEN_UNITS.map((u) => ({ unit: u, enabled: false, base_price: null, segments: [], existingId: null }))
}
const units = reactive<UnitState[]>(blankUnits())

// 模型 ID 失焦加载已有规则时的局部 loading
const existingLoading = ref(false)
/** loadExisting 请求序号：先发后至的慢响应不得覆盖当前表单 */
let existingSeq = 0

// —— 脏表单守卫（#13）：X/遮罩/Esc（before-close）与取消按钮都需要二次确认 ——
const dirtyGuard = useDirtyGuard(dialogSnapshot)

/** 快照当前编辑态：打开回填后、加载已有规则后作为基线 */
function dialogSnapshot() {
  return {
    upstreamId: upstreamId.value,
    modelId: modelId.value,
    currency: currency.value,
    contextBasis: contextBasis.value,
    units: units.map((u) => ({
      unit: u.unit,
      enabled: u.enabled,
      base_price: u.base_price,
      segments: u.segments,
      existingId: u.existingId,
    })),
  }
}

async function loadExisting(notify = false): Promise<number> {
  if (!upstreamId.value || !modelId.value.trim()) return 0
  const seq = ++existingSeq
  existingLoading.value = true
  let loaded = 0
  try {
    const found = await pricingApi.list(upstreamId.value, modelId.value.trim())
    if (seq !== existingSeq) return 0
    for (const u of units) {
      const hit = found.find((r) => r.unit === u.unit)
      if (hit) {
        u.existingId = hit.id
        u.enabled = hit.enabled
        u.base_price = Number(hit.base_price)
        u.segments = (hit.segments ?? []).map(priceToSegForm)
        currency.value = hit.currency
        contextBasis.value = hit.context_basis || 'prompt_tokens'
        loaded += 1
      } else {
        u.existingId = null
      }
    }
    if (notify && loaded > 0) {
      ElMessage.info(`已载入该模型已有的 ${loaded} 条价格规则（未保存的编辑已按已存规则覆盖）`)
    }
  } catch (e) {
    if (seq === existingSeq) ElMessage.error(errMsg(e))
  } finally {
    if (seq === existingSeq) existingLoading.value = false
  }
  return loaded
}

async function loadSuggest() {
  suggestGroups.value = []
  if (!upstreamId.value || !modelId.value.trim()) return
  try {
    const resp = await pricingApi.suggest(upstreamId.value, modelId.value.trim())
    suggestGroups.value = resp.items
  } catch {
    /* 建议不可用时静默 */
  }
}

// 上游/模型变化（失焦时）：先回填已有规则，再取参考，最后重打脏基线
async function onPairChange(notify = false) {
  await loadExisting(notify)
  loadSuggest()
  dirtyGuard.snapshot()
}

function adoptGroup(g: SuggestGroup, unit: string) {
  const targets = unit === '__all__' ? g.rules : g.rules.filter((r) => r.unit === unit)
  const curBefore = currency.value
  const adopted: string[] = []
  for (const r of targets) {
    const u = units.find((x) => x.unit === r.unit)
    if (!u) continue
    u.enabled = true
    u.base_price = Number(r.base_price)
    u.segments = (r.segments ?? []).map(priceToSegForm)
    currency.value = r.currency
    // #12：记录被覆盖的单位及字段，便于提示
    const segCount = (r.segments ?? []).length
    const segNote = segCount ? `分段 ${segCount} 段` : '分段清空'
    adopted.push(`${UNIT_LABEL(u.unit)}：基准价 ${fmtMoney(r.base_price)} ${r.currency}、${segNote}`)
  }
  if (!adopted.length) return
  // #12：成功后 ElMessage 列出被覆盖的字段（币种/单位/基准价/分段）
  const notes = [`已采用「${g.upstream_name}」：${adopted.join('；')}`]
  if (currency.value !== curBefore) notes.push(`币种 ${curBefore} → ${currency.value}`)
  notes.push('请核对后保存')
  ElMessage.info(notes.join('；'))
}

function open(prefill?: { upstream_id?: string; model_id?: string }) {
  dirtyGuard.disarm()
  clearAllUnitErrors()
  upstreamId.value = prefill?.upstream_id ?? ''
  modelId.value = prefill?.model_id ?? ''
  currency.value = 'CNY'
  contextBasis.value = 'prompt_tokens'
  suggestGroups.value = []
  units.splice(0, units.length, ...blankUnits())
  visible.value = true
  nextTick(() => formRef.value?.clearValidate())
  if (upstreamId.value && modelId.value) {
    onPairChange()
  } else {
    // 无预填：直接以空表单为基线
    dirtyGuard.snapshot()
  }
}

// 取消按钮：脏则先确认，避免误关丢修改
function onCancel() {
  dirtyGuard.confirmThen(() => {
    visible.value = false
  })
}

async function submit() {
  if (saving.value || !formRef.value) return
  try {
    await formRef.value.validate()
  } catch {
    return
  }
  clearAllUnitErrors()
  let firstUnitError: PriceUnit | null = null
  for (const u of units) {
    if (u.enabled && (u.base_price === null || Number.isNaN(Number(u.base_price)) || u.base_price <= 0)) {
      unitErrors[u.unit] = '已启用，请填写大于 0 的单价'
      if (!firstUnitError) firstUnitError = u.unit
    }
  }
  if (firstUnitError) {
    ElMessage.warning('请为已启用的计价单位填写大于 0 的单价')
    await nextTick()
    const card = document.querySelector(`.model-price-dialog .unit-card[data-unit="${firstUnitError}"]`)
    card?.scrollIntoView({ behavior: scrollBehavior(), block: 'center' })
    card?.querySelector<HTMLInputElement>('input')?.focus({ preventScroll: true })
    return
  }

  // #11：本次保存不会产生任何创建/更新/删除 → 提示而非静默成功
  const pendingCreated = units.filter((u) => u.enabled && !u.existingId).length
  const pendingUpdated = units.filter((u) => u.enabled && !!u.existingId).length
  const pendingRemoved = units.filter((u) => !u.enabled && !!u.existingId).length
  if (!pendingCreated && !pendingUpdated && !pendingRemoved) {
    ElMessage.info('未做任何修改')
    return
  }

  // #8：取消勾选 = 删除已有规则，需二次确认
  if (pendingRemoved) {
    const ok = await confirmDanger({
      title: '删除已有价格规则',
      message: `保存后将删除该模型 ${pendingRemoved} 个单位的已有价格规则。删除后这些单位不再计价（成本记为 NULL），历史已产生成本不受影响。`,
      confirmText: '确认删除并保存',
    })
    if (!ok) return
  }

  saving.value = true
  let created = 0
  let updated = 0
  let removed = 0
  const failed: string[] = []
  try {
    // 逐单位独立提交：单个单位失败不回滚其余已成功项，并逐项反馈失败原因。
    for (const u of units) {
      try {
        if (u.enabled) {
          const body: PriceRuleIn = {
            upstream_id: upstreamId.value,
            model_id: modelId.value.trim(),
            unit: u.unit,
            currency: currency.value,
            base_price: numToDecimal(u.base_price ?? 0),
            context_basis: contextBasis.value,
            segments: u.segments.length ? u.segments.map(segToPrice) : null,
            enabled: true,
          }
          if (u.existingId) {
            await pricingApi.update(u.existingId, body)
            updated++
          } else {
            const createdRule = await pricingApi.create(body)
            u.existingId = createdRule.id
            created++
          }
        } else if (u.existingId) {
          await pricingApi.remove(u.existingId)
          u.existingId = null
          removed++
        }
      } catch (e) {
        failed.push(`${u.unit}: ${errMsg(e)}`)
      }
    }
    if (failed.length) {
      ElMessage.error(`部分保存失败（已保存：新建 ${created} / 更新 ${updated} / 删除 ${removed}）：${failed.join('；')}`)
      if (created + updated + removed > 0) emit('saved')
      return
    }
    ElMessage.success(`已保存：新建 ${created} / 更新 ${updated} / 删除 ${removed}`)
    dirtyGuard.disarm()
    visible.value = false
    emit('saved')
  } finally {
    saving.value = false
  }
}

defineExpose({ open })
</script>

<style scoped>
.head-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  column-gap: var(--nx-space-4);
}
.head-grid :deep(.el-form-item__label) {
  padding-bottom: 6px;
  color: var(--nx-text-2);
  font-size: var(--nx-font-caption);
  line-height: 1.4;
}
.suggest-bar {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin: 0 0 12px;
}
.unit-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: var(--nx-space-3);
  margin-top: 2px;
}
/* 计价单位卡：内层浅底卡口径（1px 描边 + 10px 圆角 + 无阴影） */
.unit-card {
  border: 1px solid var(--nx-card-subtle-border);
  border-radius: var(--nx-radius-md);
  padding: var(--nx-space-3) var(--nx-space-4);
  background: var(--nx-card-subtle-bg);
}
.unit-card.off {
  border-color: var(--nx-border-subtle);
  background: var(--nx-inset);
}
.unit-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 4px;
}
.unit-title {
  font-size: var(--nx-font-small);
  font-weight: 600;
  color: var(--nx-text);
}
.unit-body {
  margin-top: 8px;
}
.unit-row {
  display: flex;
  align-items: center;
  gap: 8px;
}
.unit-label {
  font-size: var(--nx-font-caption);
  color: var(--nx-text-2);
  width: 30px;
  flex-shrink: 0;
}
.unit-segs {
  margin-top: var(--nx-space-2);
  --el-collapse-header-height: 36px;
}
@media (max-width: 839px) {
  /* 手机触控：分段折叠头 ≥ 40px（--nx-touch） */
  .unit-segs {
    --el-collapse-header-height: var(--nx-touch);
  }
}
.segs-title {
  font-size: var(--nx-font-caption);
  color: var(--nx-text-2);
}
.unit-off {
  padding: 10px 0 4px;
  text-align: center;
}
.unit-error {
  margin: 0 0 6px;
  color: var(--nx-danger);
  font-size: var(--nx-font-caption);
  line-height: 1.4;
}
.unit-card.has-error {
  border-color: var(--nx-danger-border);
}
/* 模型 ID 输入框 suffix 局部加载旋转图标 */
.spin-icon {
  animation: mpd-spin 1.1s linear infinite;
}
@keyframes mpd-spin {
  from {
    transform: rotate(0deg);
  }
  to {
    transform: rotate(360deg);
  }
}
@media (max-width: 839px) {
  .head-grid,
  .unit-grid {
    grid-template-columns: 1fr;
  }
  .suggest-bar {
    margin-left: 0;
  }
}
</style>
