<template>
  <el-drawer
    v-model="visible"
    :title="isEdit ? '编辑价格规则' : '新建价格规则'"
    :size="isMobile ? '100%' : 'min(860px, 96vw)'"
    class="drawer-form"
    :close-on-click-modal="false"
    :before-close="handleBeforeClose"
    destroy-on-close
  >
    <el-form
      ref="formRef"
      :model="form"
      :rules="rules"
      label-position="top"
      class="rule-form"
      @submit.prevent
      @keyup.enter="onFormKeyEnter"
    >
      <nav class="form-nav" aria-label="表单分区">
        <el-button size="small" @click="scrollToSection('rule-basic')">基础</el-button>
        <el-button size="small" @click="scrollToSection('rule-price')">维度与分段</el-button>
        <el-button size="small" @click="scrollToSection('rule-period')">生效与排序</el-button>
        <el-button size="small" @click="scrollToSection('rule-reference')">参考工具</el-button>
      </nav>

      <section id="rule-basic" class="form-section">
        <div class="form-section-head">
          <div>
            <h3>基础</h3>
            <p>选择上游与模型，并确认计价口径</p>
          </div>
        </div>
        <div class="form-grid">
          <el-form-item label="上游" prop="upstream_id">
            <el-select class="w-full" v-model="form.upstream_id" filterable placeholder="请选择上游">
              <el-option v-for="u in upstreams" :key="u.id" :value="u.id" :label="u.name" />
            </el-select>
          </el-form-item>

          <el-form-item label="模型 ID" prop="model_id">
            <el-input v-model="form.model_id" placeholder="如 gpt-4o / gemini-2.0-flash" clearable />
          </el-form-item>

          <el-form-item label="计价单位" prop="unit">
            <el-select class="w-full" v-model="form.unit">
              <el-option v-for="o in UNIT_OPTIONS" :key="o.value" :value="o.value" :label="o.label" />
            </el-select>
          </el-form-item>

          <el-form-item label="币种" prop="currency">
            <el-radio-group v-model="form.currency">
              <el-radio-button v-for="c in CURRENCIES" :key="c" :value="c">{{ c }}</el-radio-button>
            </el-radio-group>
          </el-form-item>

          <el-form-item label="基础单价" prop="base_price">
            <el-input-number class="w-full" v-model="form.base_price" :min="0" :precision="10" :controls="false" />
            <p class="form-hint">按计价单位设置（如每 1M token / 每张 / 每秒）</p>
          </el-form-item>

          <el-form-item label="上下文基准" prop="context_basis">
            <el-select class="w-full" v-model="form.context_basis">
              <el-option value="prompt_tokens" label="按 prompt_tokens（仅输入 token）" />
              <el-option value="total_tokens" label="按 total_tokens（输入 + 输出）" />
            </el-select>
            <p class="form-hint">分段「min/max_prompt_tokens」按此基准判定</p>
          </el-form-item>
        </div>
      </section>

      <section id="rule-price" class="form-section">
        <div class="form-section-head">
          <div>
            <h3>维度与分段</h3>
            <p>按图片/视频维度，或按上下文长度、时段设置阶梯价</p>
          </div>
        </div>

        <el-form-item v-if="isMediaUnit(form.unit)" label="维度" prop="dimensions">
          <div class="dim-editor">
            <p class="form-hint">
              图片/视频按维度（dimensions）计价。维度键建议：
              <el-tag v-for="k in DIMENSION_KEY_HINTS" :key="k" size="small" effect="plain" class="dim-khint">
                {{ k }}
              </el-tag>
              。dimension_key 由服务端根据请求自动归一化，请勿手工填写。
            </p>
            <div v-for="(d, di) in form.dimensions" :key="di" class="dim-row">
              <el-input v-model="d.key" placeholder="维度键" class="dim-key" clearable />
              <el-input v-model="d.value" placeholder="维度值" class="dim-value" clearable />
              <el-button size="small" :icon="Delete" aria-label="删除维度" @click="removeDim(di)" />
            </div>
            <div class="dim-actions">
              <el-button size="small" :icon="Plus" @click="addDim">新增维度</el-button>
              <span class="hint">纯数字维度值会按数值匹配（如 1024 → 1024）；需按字符串匹配时请避免纯数字输入。</span>
            </div>
          </div>
        </el-form-item>

        <el-form-item label="分段" prop="segments">
          <div class="w-full">
            <SegmentsEditor ref="segEditorRef" v-model="form.segments" :unit="form.unit" />
          </div>
        </el-form-item>
      </section>

      <section id="rule-period" class="form-section">
        <div class="form-section-head">
          <div>
            <h3>生效与排序</h3>
            <p>控制规则生效时间、命中优先级与启用状态</p>
          </div>
        </div>
        <div class="form-grid">
          <el-form-item label="有效期开始" prop="effective_from">
            <el-date-picker
              class="w-full"
              v-model="form.effective_from"
              type="datetime"
              value-format="YYYY-MM-DD HH:mm:ss"
              placeholder="（可选）"
              clearable
            />
          </el-form-item>

          <el-form-item label="有效期结束" prop="effective_to">
            <el-date-picker
              class="w-full"
              v-model="form.effective_to"
              type="datetime"
              value-format="YYYY-MM-DD HH:mm:ss"
              placeholder="（可选）"
              clearable
            />
          </el-form-item>

          <el-form-item label="优先级">
            <el-input-number class="w-full" v-model="form.priority" :min="0" />
            <p class="form-hint">数值大优先</p>
          </el-form-item>

          <el-form-item label="排序">
            <el-input-number class="w-full" v-model="form.sort_order" :min="0" />
          </el-form-item>

          <el-form-item label="启用">
            <div class="switch-line">
              <el-switch v-model="form.enabled" />
              <span class="form-hint">关闭后该规则不参与计价</span>
            </div>
          </el-form-item>
        </div>
      </section>

      <section id="rule-reference" class="form-section">
        <div class="form-section-head">
          <div>
            <h3>参考工具</h3>
            <p>从其他上游复制同类定价，或用倍率快速换算单价</p>
          </div>
        </div>

        <div class="ref-block">
          <h4>猜你想用</h4>
          <SuggestCard
            :upstream="form.upstream_id"
            :model="form.model_id"
            :current-upstream-id="form.upstream_id"
            @adopt="adoptRule"
          />
        </div>

        <el-collapse v-model="calcOpen" class="ref-block">
          <el-collapse-item name="calc">
            <template #title><span class="ref-title">倍率试算器</span></template>
            <MultiplierCalc @fill="fillBasePrice" />
          </el-collapse-item>
        </el-collapse>
      </section>
    </el-form>

    <template #footer>
      <el-button @click="onCancel">取消</el-button>
      <el-button type="primary" :loading="saving" @click="submit">保存</el-button>
    </template>
  </el-drawer>
</template>

<script setup lang="ts">
import { reactive, ref } from 'vue'
import { ElMessage, type FormInstance, type FormRules } from 'element-plus'
import { Delete, Plus } from '@element-plus/icons-vue'
import dayjs from 'dayjs'
import { pricingApi } from '@/api'
import { errMsg } from '@/api/http'
import { CURRENCIES, DIMENSION_KEY_HINTS, UNIT_OPTIONS } from '@/utils/consts'
import { useDirtyGuard } from '@/composables/useDirtyGuard'
import { useBreakpoint } from '@/composables/useBreakpoint'
import type { PriceRuleIn, PriceRuleRow, UpstreamOut } from '@/api/types'
import SegmentsEditor from './SegmentsEditor.vue'
import SuggestCard from './SuggestCard.vue'
import MultiplierCalc from './MultiplierCalc.vue'
import {
  isMediaUnit,
  numToDecimal,
  parseDimValue,
  priceToSegForm,
  segToPrice,
  type RuleFormState,
} from './types'

defineProps<{ upstreams: UpstreamOut[] }>()
const { isMobile } = useBreakpoint()
const emit = defineEmits<{ (e: 'saved'): void }>()

const visible = ref(false)
const saving = ref(false)
const isEdit = ref(false)
const editingId = ref('')
const calcOpen = ref<string[]>([])
const formRef = ref<FormInstance>()
const segEditorRef = ref<InstanceType<typeof SegmentsEditor>>()

// 脏表单防丢守卫：Esc/X/遮罩走 confirmClose，取消按钮走 confirmThen，保存成功后 disarm
const { snapshot, disarm, confirmClose, confirmThen } = useDirtyGuard(() => form)

function defaultForm(): RuleFormState {
  return {
    upstream_id: '',
    model_id: '',
    unit: 'token_in',
    currency: 'CNY',
    base_price: null,
    context_basis: 'prompt_tokens',
    dimensions: [],
    segments: [],
    effective_from: '',
    effective_to: '',
    priority: 10,
    sort_order: 0,
    enabled: true,
  }
}

const form = reactive<RuleFormState>(defaultForm())

function validateEffective(_r: unknown, _v: unknown, cb: (e?: Error) => void) {
  if (form.effective_from && form.effective_to) {
    if (dayjs(form.effective_to).isBefore(dayjs(form.effective_from))) {
      return cb(new Error('有效期结束需晚于开始'))
    }
  }
  cb()
}

const rules: FormRules = {
  upstream_id: [{ required: true, message: '请选择上游', trigger: 'change' }],
  model_id: [{ required: true, message: '请输入模型 ID', trigger: 'blur' }],
  base_price: [
    {
      validator: (_r, v: number | null, cb) => {
        if (v === null || v === undefined) return cb(new Error('请输入基础单价'))
        if (Number.isNaN(Number(v)) || v <= 0) return cb(new Error('基础单价需大于 0'))
        cb()
      },
      trigger: 'blur',
    },
  ],
  effective_from: [{ validator: validateEffective, trigger: 'change' }],
  effective_to: [{ validator: validateEffective, trigger: 'change' }],
}

function open(rule?: PriceRuleRow, prefill?: { upstream_id?: string; model_id?: string }) {
  isEdit.value = !!rule
  editingId.value = rule?.id ?? ''
  calcOpen.value = []
  const base = defaultForm()
  if (rule) {
    base.upstream_id = rule.upstream_id
    base.model_id = rule.model_id
    base.unit = rule.unit
    base.currency = rule.currency
    base.base_price = Number(rule.base_price)
    base.context_basis = rule.context_basis || 'prompt_tokens'
    base.dimensions = Object.entries(rule.dimensions ?? {}).map(([k, v]) => ({ key: k, value: String(v) }))
    base.segments = (rule.segments ?? []).map(priceToSegForm)
    base.effective_from = rule.effective_from ? dayjs(rule.effective_from).format('YYYY-MM-DD HH:mm:ss') : ''
    base.effective_to = rule.effective_to ? dayjs(rule.effective_to).format('YYYY-MM-DD HH:mm:ss') : ''
    base.priority = rule.priority
    base.sort_order = rule.sort_order
    base.enabled = rule.enabled
  }
  if (prefill) {
    if (prefill.upstream_id) base.upstream_id = prefill.upstream_id
    if (prefill.model_id) base.model_id = prefill.model_id
  }
  Object.assign(form, base)
  visible.value = true
  snapshot()
}

function addDim() {
  form.dimensions.push({ key: '', value: '' })
}

function removeDim(i: number) {
  form.dimensions.splice(i, 1)
}

function adoptRule(rule: PriceRuleRow) {
  form.unit = rule.unit
  form.currency = rule.currency
  form.base_price = Number(rule.base_price)
  form.context_basis = rule.context_basis || 'prompt_tokens'
  form.segments = (rule.segments ?? []).map(priceToSegForm)
  form.dimensions = Object.entries(rule.dimensions ?? {}).map(([k, v]) => ({ key: k, value: String(v) }))
  ElMessage.info('已复制参考字段，请核对后保存')
}

function fillBasePrice(v: number) {
  form.base_price = v
}

/** 分段校验发现的问题：idx 为分段下标（0 起），msg 为带具体分段序号的中文提示 */
interface SegIssue {
  idx: number
  msg: string
}

/** 提交前统一校验各分段：空价 / 死段 / 不完整时间窗口。返回所有问题，空数组即通过 */
function findSegmentIssues(): SegIssue[] {
  const issues: SegIssue[] = []
  form.segments.forEach((seg, i) => {
    const n = i + 1
    const name = seg.name?.trim()
    const loc = name ? `第 ${n} 段「${name}」` : `第 ${n} 段`
    // 空价不允许：这里拦截，避免 buildBody → segToPrice 把空价静默转 "0" 落库
    const p = seg.price
    if (p === null || p === undefined || Number.isNaN(Number(p)) || String(p).trim() === '') {
      issues.push({ idx: i, msg: `${loc}：单价必填` })
    }
    // 死段：min_prompt_tokens > max_prompt_tokens，区间为空永远不命中
    if (
      seg.min_prompt_tokens !== null &&
      seg.min_prompt_tokens !== undefined &&
      seg.max_prompt_tokens !== null &&
      seg.max_prompt_tokens !== undefined &&
      seg.min_prompt_tokens > seg.max_prompt_tokens
    ) {
      issues.push({
        idx: i,
        msg: `${loc}：上下文下限 ${seg.min_prompt_tokens} > 上限 ${seg.max_prompt_tokens}，为永不命中的死段`,
      })
    }
    // 不完整时间窗口：start/end 只填了一边
    seg.windows.forEach((w, wi) => {
      const s = (w.start ?? '').trim()
      const e = (w.end ?? '').trim()
      if ((s && !e) || (!s && e)) {
        issues.push({
          idx: i,
          msg: `${loc}：第 ${wi + 1} 个时间窗口只填写了「${s ? '开始' : '结束'}」，开始与结束需成对填写`,
        })
      }
    })
  })
  return issues
}

/** 弹窗关闭（X / Esc / 遮罩）经脏表单守卫放行 */
function handleBeforeClose(done: () => void) {
  confirmClose(done)
}

/** 取消按钮：脏则二次确认后关闭 */
function onCancel() {
  confirmThen(() => {
    visible.value = false
  })
}

/** 表单内按 Enter 触发保存；排除 el-select 展开选择与 textarea 换行等输入场景 */
function onFormKeyEnter(e: KeyboardEvent) {
  const target = e.target as HTMLElement | null
  if (!target) return
  if (target.closest('.el-select')) return
  if (target.closest('button')) return
  if (target.tagName === 'TEXTAREA') return
  submit()
}

function buildBody(): PriceRuleIn {
  const body: PriceRuleIn = {
    upstream_id: form.upstream_id,
    model_id: form.model_id.trim(),
    unit: form.unit,
    currency: form.currency,
    base_price: numToDecimal(form.base_price ?? 0),
    context_basis: form.context_basis,
    priority: form.priority,
    sort_order: form.sort_order,
    enabled: form.enabled,
    effective_from: form.effective_from ? dayjs(form.effective_from).toISOString() : null,
    effective_to: form.effective_to ? dayjs(form.effective_to).toISOString() : null,
  }
  if (isMediaUnit(form.unit)) {
    const dims: Record<string, unknown> = {}
    for (const d of form.dimensions) {
      const k = d.key.trim()
      if (!k) continue
      dims[k] = parseDimValue(d.value)
    }
    body.dimensions = Object.keys(dims).length ? dims : null
  } else {
    body.dimensions = null
  }
  body.segments = form.segments.length ? form.segments.map(segToPrice) : null
  return body
}

async function submit() {
  if (!formRef.value || saving.value) return
  try {
    await formRef.value.validate()
  } catch {
    return
  }
  // 分段一致性校验（空价 / 死段 / 不完整时间窗口）统一在提交前执行，失败不落库并滚动定位
  const segIssues = findSegmentIssues()
  if (segIssues.length) {
    ElMessage.error(segIssues.map((s) => s.msg).join('；'))
    segEditorRef.value?.scrollToSeg(segIssues[0].idx)
    return
  }
  saving.value = true
  try {
    const body = buildBody()
    if (isEdit.value) {
      await pricingApi.update(editingId.value, body)
      ElMessage.success('规则已更新')
    } else {
      await pricingApi.create(body)
      ElMessage.success('规则已创建')
    }
    disarm()
    visible.value = false
    emit('saved')
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    saving.value = false
  }
}

/** 表单内锚点跳转：抽屉自身滚动，滚动位置由 CSS scroll-margin-top 预留 */
function scrollToSection(id: string) {
  document.getElementById(id)?.scrollIntoView({ behavior: 'smooth', block: 'start' })
}

defineExpose({ open })
</script>

<style scoped>
.rule-form {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

/* 分区导航：吸顶横向胶囊，窄屏可横向滑动 */
.form-nav {
  position: sticky;
  top: 0;
  z-index: 4;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px;
  margin: -4px 0 0;
  overflow-x: auto;
  border-radius: var(--nx-radius-lg);
  background: var(--nx-subtle);
  scrollbar-width: none;
}
.form-nav::-webkit-scrollbar {
  display: none;
}
.form-nav :deep(.el-button) {
  flex: none;
  margin-left: 0;
  border: 1px solid transparent;
  border-radius: 999px;
  background: transparent;
  color: var(--nx-text-2);
}
.form-nav :deep(.el-button:hover) {
  border-color: var(--nx-border-subtle);
  background: var(--nx-surface);
  color: var(--nx-text);
}

.form-section {
  padding: 16px;
  border: 1px solid var(--nx-border-subtle);
  border-radius: 18px;
  background: var(--nx-surface);
  box-shadow: var(--nx-shadow-card);
  scroll-margin-top: 56px;
}
.form-section-head {
  margin-bottom: 12px;
}
.form-section-head h3 {
  margin: 0;
  color: var(--nx-text);
  font-size: var(--nx-font-title);
  font-weight: 600;
  line-height: 1.4;
}
.form-section-head p {
  margin: 2px 0 0;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
}

.rule-form :deep(.el-form-item) {
  margin-bottom: 14px;
}
.rule-form :deep(.el-form-item__label) {
  padding-bottom: 6px;
  color: var(--nx-text-2);
  font-size: var(--nx-font-caption);
  line-height: 1.4;
}
.rule-form :deep(.el-form-item__content) {
  flex-wrap: wrap;
}
.form-grid {
  display: grid;
  grid-template-columns: 1fr;
  gap: 0 16px;
}
@media (min-width: 720px) {
  .form-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
.form-hint {
  width: 100%;
  margin: 6px 0 0;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
}
.switch-line {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px;
  min-height: 32px;
}
.switch-line .form-hint {
  margin: 0;
}

.dim-editor {
  width: 100%;
}
.dim-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 8px;
}
.dim-key {
  width: 200px;
}
.dim-value {
  flex: 1;
  min-width: 0;
}
.dim-khint {
  margin: 0 4px;
}
.dim-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.ref-block + .ref-block {
  margin-top: 12px;
}
.ref-block h4 {
  margin: 0 0 8px;
  color: var(--nx-text);
  font-size: var(--nx-font-small);
  font-weight: 600;
}
.ref-block :deep(.el-collapse) {
  border-top: 0;
  border-bottom: 0;
}
.ref-block :deep(.el-collapse-item__header) {
  height: auto;
  padding: 8px 0;
  border-bottom: 0;
  background: transparent;
  font-weight: 600;
}
.ref-block :deep(.el-collapse-item__wrap) {
  border-bottom: 0;
  background: transparent;
}
.ref-title {
  color: var(--nx-text);
  font-size: var(--nx-font-small);
}

@media (max-width: 359px) {
  .form-nav {
    gap: 2px;
    padding: 4px;
  }
  .form-nav :deep(.el-button) {
    padding: 5px 8px;
    font-size: var(--nx-font-caption);
  }
}
@media (max-width: 599px) {
  .form-section {
    padding: 14px;
    border-radius: 16px;
  }
  .dim-row {
    flex-wrap: wrap;
  }
  .dim-key,
  .dim-value {
    width: 100%;
    flex: 1 1 100%;
  }
}
</style>
