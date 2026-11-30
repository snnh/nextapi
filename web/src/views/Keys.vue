<template>
  <div class="page" v-loading="pageLoading">
    <div class="page-head">
      <p class="page-desc">
        密钥格式为 <span class="mono">sk-nx-…</span>。完整值只在创建或轮换时显示一次，之后无法再查看。
      </p>
      <div class="page-head-actions">
        <el-button type="primary" :icon="Plus" title="新建密钥" aria-label="新建密钥" @click="openCreate">
          <span v-if="!isNarrow">新建密钥</span>
        </el-button>
        <el-button :icon="Refresh" :loading="pageLoading" title="刷新" aria-label="刷新" @click="loadKeys">
          <span v-if="!isNarrow">刷新</span>
        </el-button>
      </div>
    </div>

    <div class="toolbar">
      <el-input
        v-model="searchText"
        class="search-input"
        clearable
        :prefix-icon="Search"
        placeholder="按名称 / 前缀搜索"
      />
      <div class="view-chips" role="group" aria-label="状态筛选">
        <button
          v-for="f in statusFilters"
          :key="f.value"
          type="button"
          class="view-chip"
          :class="{ 'is-active': statusFilter === f.value }"
          :disabled="f.value !== 'all' && f.count === 0"
          :aria-pressed="statusFilter === f.value"
          @click="statusFilter = f.value"
        >
          {{ f.label }}<span v-if="f.value !== 'all'" class="chip-count">{{ f.count }}</span>
        </button>
      </div>
    </div>

    <el-card shadow="never" class="section-card">
      <ErrorState v-if="listError" :message="`密钥列表加载失败：${listError}`" @retry="loadKeys" />
      <template v-else>
        <!-- 首屏：骨架行，避免整页遮罩 -->
        <div v-if="firstLoad" class="key-skeleton" aria-busy="true" aria-label="密钥加载中">
          <div v-for="i in 5" :key="i" class="key-skeleton-row">
            <SkeletonBlock width="150px" height="14" />
            <SkeletonBlock width="180px" height="13" />
            <SkeletonBlock :width="i % 2 ? '38%' : '52%'" height="13" />
          </div>
        </div>
        <el-table
          v-else-if="!isNarrow"
          :data="pagedKeys"
          :row-key="(row: ApiKeyRow) => row.id"
          size="small"
        >
          <template #empty>
            <EmptyState
              v-if="hasFilter"
              title="没有匹配的密钥"
              description="清空搜索或切换状态再试。"
              :icon="Search"
            >
              <template #actions>
                <el-button @click="clearFilters">清空筛选</el-button>
              </template>
            </EmptyState>
            <EmptyState
              v-else
              title="还没有创建密钥"
              description="创建后即可调用网关；完整密钥只显示一次。"
              :icon="Key"
            >
              <template #actions>
                <el-button type="primary" :icon="Plus" @click="openCreate">新建密钥</el-button>
              </template>
            </EmptyState>
          </template>

          <!-- 密钥：前缀是唯一标识（主行），名称与配置折到副行 -->
          <el-table-column label="密钥" :min-width="isTablet ? 200 : 260">
            <template #default="{ row }">
              <div class="key-head">
                <button
                  type="button"
                  class="key-prefix mono"
                  title="点击复制前缀"
                  @click="onRowAction('copy', row)"
                >{{ row.prefix }}</button>
                <el-tag v-if="keyStatus(row) === 'expired'" size="small" type="danger" effect="plain">已过期</el-tag>
                <el-tag v-if="rotatingId === row.id" size="small" type="info" effect="plain">轮换中</el-tag>
              </div>
              <div class="key-title">{{ row.name && row.name.trim() ? row.name : '(未命名)' }}</div>
              <div class="meta-list key-meta">
                <span class="meta-item">{{ modelsSummary(row) }}</span>
                <span v-if="row.quota_limit != null" class="meta-item">{{ quotaText(row) }}</span>
                <span v-if="row.debug_enabled" class="meta-item">调试开启</span>
                <span v-if="row.expires_at" class="meta-item">{{ fmtTime(row.expires_at) }} 到期</span>
              </div>
            </template>
          </el-table-column>

          <el-table-column label="启用" :width="isNarrow ? 70 : isTablet ? 56 : 80" align="center">
            <template #default="{ row }">
              <el-switch
                v-model="row.enabled"
                :loading="togglingSet.has(row.id)"
                :aria-label="`启用密钥 ${row.name || row.prefix}`"
                @change="(val: boolean) => toggleEnabled(row, val)"
              />
            </template>
          </el-table-column>

          <el-table-column v-if="!isNarrow" label="限流" :width="isTablet ? 130 : 150">
            <template #default="{ row }">
              <span>{{ rateText(row) }}</span>
            </template>
          </el-table-column>

          <el-table-column v-if="!isNarrow && !isTablet" label="配额" min-width="170">
            <template #default="{ row }">
              <span v-if="row.quota_limit != null">{{ quotaText(row) }}</span>
              <span v-else>—</span>
            </template>
          </el-table-column>

          <el-table-column v-if="!isNarrow && !isTablet" label="最近使用" width="180">
            <template #default="{ row }">{{ fmtTime(row.last_used_at) }}</template>
          </el-table-column>

          <!-- 操作：桌面编辑 + 更多；平板/手机收进下拉 -->
          <el-table-column
            label="操作"
            :width="isNarrow || isTablet ? 88 : 150"
            :fixed="isNarrow ? false : 'right'"
          >
            <template #default="{ row }">
              <el-dropdown
                v-if="isNarrow || isTablet"
                trigger="click"
                @command="(c: string) => onRowAction(c, row)"
              >
                <el-button size="small">
                  操作<el-icon class="el-icon--right"><ArrowDown /></el-icon>
                </el-button>
                <template #dropdown>
                  <el-dropdown-menu>
                    <el-dropdown-item command="edit">编辑</el-dropdown-item>
                    <el-dropdown-item command="rotate">轮换</el-dropdown-item>
                    <el-dropdown-item command="copy">复制前缀</el-dropdown-item>
                    <el-dropdown-item command="delete" divided style="color: var(--nx-danger)">删除</el-dropdown-item>
                  </el-dropdown-menu>
                </template>
              </el-dropdown>
              <RowActions v-else label="密钥操作">
                <el-button size="small" @click="openEdit(row)">编辑</el-button>
                <el-dropdown trigger="click" @command="(c: string) => onRowAction(c, row)">
                  <el-button size="small">
                    更多<el-icon class="el-icon--right"><ArrowDown /></el-icon>
                  </el-button>
                  <template #dropdown>
                    <el-dropdown-menu>
                      <el-dropdown-item command="rotate">轮换</el-dropdown-item>
                      <el-dropdown-item command="copy">复制前缀</el-dropdown-item>
                      <el-dropdown-item command="delete" divided style="color: var(--nx-danger)">删除</el-dropdown-item>
                    </el-dropdown-menu>
                  </template>
                </el-dropdown>
              </RowActions>
            </template>
          </el-table-column>
        </el-table>

        <!-- 手机：卡片列表（前缀 + 状态 + 名称 + 关键配置 + 启用开关） -->
        <div v-else class="key-cards">
          <EmptyState
            v-if="!pagedKeys.length && hasFilter"
            title="没有匹配的密钥"
            description="清空搜索或切换状态再试。"
            :icon="Search"
          >
            <template #actions>
              <el-button @click="clearFilters">清空筛选</el-button>
            </template>
          </EmptyState>
          <EmptyState
            v-else-if="!pagedKeys.length"
            title="还没有创建密钥"
            description="创建后即可调用网关；完整密钥只显示一次。"
            :icon="Key"
          >
            <template #actions>
              <el-button type="primary" :icon="Plus" @click="openCreate">新建密钥</el-button>
            </template>
          </EmptyState>
          <article v-for="row in pagedKeys" :key="row.id" class="key-card">
            <div class="key-card-head">
              <button
                type="button"
                class="key-prefix mono"
                title="点击复制前缀"
                @click="onRowAction('copy', row)"
              >{{ row.prefix }}</button>
              <el-tag v-if="keyStatus(row) === 'expired'" size="small" type="danger" effect="plain">已过期</el-tag>
              <el-tag v-if="rotatingId === row.id" size="small" type="info" effect="plain">轮换中</el-tag>
              <span class="spacer" />
              <el-switch
                v-model="row.enabled"
                size="small"
                :loading="togglingSet.has(row.id)"
                :aria-label="`启用密钥 ${row.name || row.prefix}`"
                @change="(val: boolean) => toggleEnabled(row, val)"
              />
            </div>
            <div class="key-card-title">{{ row.name && row.name.trim() ? row.name : '(未命名)' }}</div>
            <div class="key-card-meta">
              <span>{{ modelsSummary(row) }}</span>
              <span>{{ rateText(row) }}</span>
              <span v-if="row.quota_limit != null">{{ quotaText(row) }}</span>
              <span v-if="row.debug_enabled">调试开启</span>
              <span v-if="row.expires_at">{{ fmtTime(row.expires_at) }} 到期</span>
            </div>
            <div class="key-card-foot">
              <span class="hint">最近使用 {{ fmtTime(row.last_used_at) }}</span>
              <div class="spacer" />
              <el-button size="small" @click="openEdit(row)">编辑</el-button>
              <el-dropdown trigger="click" @command="(c: string) => onRowAction(c, row)">
                <el-button size="small">
                  更多<el-icon class="el-icon--right"><ArrowDown /></el-icon>
                </el-button>
                <template #dropdown>
                  <el-dropdown-menu>
                    <el-dropdown-item command="rotate">轮换</el-dropdown-item>
                    <el-dropdown-item command="copy">复制前缀</el-dropdown-item>
                    <el-dropdown-item command="delete" divided style="color: var(--nx-danger)">删除</el-dropdown-item>
                  </el-dropdown-menu>
                </template>
              </el-dropdown>
            </div>
          </article>
        </div>

        <TablePager
          v-model:page="currentPage"
          v-model:size="pageSize"
          :total="filteredKeys.length"
          :page-sizes="[10, 20, 50]"
        />
      </template>
    </el-card>

    <!-- 新建 / 编辑弹窗 -->
    <el-dialog
      v-model="dialogVisible"
      :title="dialogTitle"
      class="dlg-wide long-form"
      :close-on-click-modal="false"
      :close-on-press-escape="!showingSecret"
      :show-close="!showingSecret"
      :before-close="handleBeforeClose"
      destroy-on-close
      @closed="onDialogClosed"
    >
      <!-- 完整 Key 展示（创建/轮换成功） -->
      <template v-if="secretKey">
        <div class="secret-view">
          <el-alert
            type="error"
            :closable="false"
            show-icon
            title="请保存完整密钥"
            description="关闭后无法再次查看，请先复制保存。"
          />
          <div class="secret-key mono">{{ secretKey }}</div>
          <div class="secret-actions">
            <el-button type="primary" :icon="CopyDocument" @click="copySecret">一键复制密钥</el-button>
            <el-button :icon="CopyDocument" @click="copyCurl">复制调用示例</el-button>
          </div>

          <el-divider content-position="left">调用信息</el-divider>
          <el-descriptions :column="1" border size="small" class="secret-desc">
            <el-descriptions-item label="网关地址">
              <CopyText :text="gatewayAddr" />
            </el-descriptions-item>
            <el-descriptions-item label="模型名">
              填写「模型」页中的对外模型名（如 <span class="mono">gpt-4o-mini</span>），别名同样可用
            </el-descriptions-item>
          </el-descriptions>
          <pre class="code">{{ curlExample }}</pre>
          <div class="hint">
            兼容 OpenAI / Anthropic / Gemini 官方 SDK：base_url 填网关地址，api_key 填本密钥。
          </div>
        </div>
      </template>

      <!-- 表单（新建 / 编辑） -->
      <el-form v-else ref="formRef" :model="form" :rules="rules" label-width="130px" @submit.prevent>
        <el-divider content-position="left">基本信息</el-divider>

        <el-form-item label="名称">
          <el-input v-model="form.name" placeholder="名称（可留空）" clearable />
        </el-form-item>

        <el-form-item v-if="isEdit" label="启用">
          <el-switch v-model="form.enabled" />
        </el-form-item>

        <el-divider content-position="left">模型与限流</el-divider>

        <el-form-item label="模型白名单">
          <el-input
            v-model="form.modelsText"
            type="textarea"
            :rows="3"
            :disabled="form.modelsClear"
            :placeholder="
              isEdit
                ? '每行一个模型，支持 * 通配；留空则保持原有白名单'
                : '每行一个模型，支持 * 通配；留空表示不限制'
            "
          />
          <el-checkbox v-if="isEdit" v-model="form.modelsClear">清除模型白名单（恢复全部模型）</el-checkbox>
        </el-form-item>

        <el-form-item label="速率限制">
          <div class="rate-row">
            <span class="rate-label">RPM</span>
            <el-input-number v-model="form.rpm" :min="0" :precision="0" :step="1" :controls="false" placeholder="留空不限" />
          </div>
          <div class="rate-row" style="margin-top: 8px">
            <span class="rate-label">TPM</span>
            <el-input-number v-model="form.tpm" :min="0" :precision="0" :step="1" :controls="false" placeholder="留空不限" />
          </div>
        </el-form-item>

        <el-divider content-position="left">配额与时效</el-divider>

        <el-form-item label="用量上限" prop="quota_limit">
          <div v-if="form.quotaClear" class="hint">已清除（不限），如需重新设置请取消勾选「清除配额」。</div>
          <template v-else>
            <div class="rate-row">
              <el-input-number v-model="form.quota_limit" :min="0" :precision="0" :step="1000" :controls="false" placeholder="留空 = 不限" />
              <el-select v-model="form.quota_unit" class="quota-select" placeholder="单位">
                <el-option v-for="o in QUOTA_UNIT_OPTIONS" :key="o.value" :value="o.value" :label="o.label" />
              </el-select>
              <el-select v-model="form.quota_window" class="quota-select" placeholder="窗口">
                <el-option v-for="o in QUOTA_WINDOW_OPTIONS" :key="o.value" :value="o.value" :label="o.label" />
              </el-select>
            </div>
            <div class="hint">设置上限时需同时选择单位和窗口；清空上限即不限。</div>
          </template>
          <el-checkbox v-if="isEdit" v-model="form.quotaClear">清除配额（不限）</el-checkbox>
        </el-form-item>

        <el-form-item label="到期时间">
          <el-date-picker
            v-model="form.expires_at"
            type="datetime"
            value-format="YYYY-MM-DD HH:mm:ss"
            :disabled="form.expiresClear"
            :disabled-date="disablePastDate"
            placeholder="留空 = 永不过期"
            class="date-field"
          />
          <el-checkbox v-if="isEdit" v-model="form.expiresClear">清除到期时间（永不过期）</el-checkbox>
        </el-form-item>

        <el-collapse v-model="advancedOpen" class="advanced-collapse">
          <el-collapse-item name="passthrough">
            <template #title>
              <span class="collapse-title">透传授权</span>
              <span class="collapse-hint">低频：仅在允许 /v1/upstream 透传时配置</span>
            </template>
            <el-form-item label="允许上游透传">
              <el-switch v-model="form.allow_upstream_passthrough" />
            </el-form-item>

            <el-form-item label="透传上游">
              <el-input
                v-model="form.passthroughText"
                type="textarea"
                :rows="3"
                :disabled="form.passthroughClear"
                placeholder="每行一个上游名，用于 /v1/upstream/{name} 透传"
              />
              <el-checkbox v-if="isEdit" v-model="form.passthroughClear">清除透传上游</el-checkbox>
            </el-form-item>
          </el-collapse-item>
          <el-collapse-item name="debug">
            <template #title>
              <span class="collapse-title">调试记录</span>
              <span class="collapse-hint">完整记录请求/响应，到期自动关闭</span>
            </template>
            <el-form-item label="调试模式">
              <el-switch v-model="form.debug_enabled" />
            </el-form-item>

            <el-form-item label="调试到期">
              <el-date-picker
                v-model="form.debug_expires_at"
                type="datetime"
                value-format="YYYY-MM-DD HH:mm:ss"
                :disabled-date="disablePastDate"
                placeholder="可清空；到期自动关闭"
                class="date-field"
              />
              <div class="hint w-full">
                完整记录请求与响应（已脱敏），到期自动关闭。
              </div>
            </el-form-item>
          </el-collapse-item>
        </el-collapse>

      </el-form>

      <template #footer>
        <template v-if="secretKey">
          <el-button @click="closeSecret">完成</el-button>
          <el-button type="primary" @click="gotoModels">去配置模型</el-button>
        </template>
        <template v-else>
          <el-button @click="handleCancel">取消</el-button>
          <el-button type="primary" :loading="saving" @click="submit">保存</el-button>
        </template>
      </template>
    </el-dialog>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { ElMessage, type FormInstance, type FormRules } from 'element-plus'
import { ArrowDown, CopyDocument, Key, Plus, Refresh, Search } from '@element-plus/icons-vue'
import dayjs from 'dayjs'
import { keyApi } from '@/api'
import { errMsg } from '@/api/http'
import { useDirtyGuard } from '@/composables/useDirtyGuard'
import { confirmDanger } from '@/utils/confirm'
import { copyText } from '@/utils/clipboard'
import { QUOTA_UNIT_LABELS, QUOTA_WINDOW_LABELS } from '@/utils/consts'
import { gatewayBase } from '@/utils/base'
import { fmtInt, fmtMoney, fmtTime, fmtTokens } from '@/utils/format'
import CopyText from '@/components/common/CopyText.vue'
import EmptyState from '@/components/common/EmptyState.vue'
import ErrorState from '@/components/common/ErrorState.vue'
import RowActions from '@/components/common/RowActions.vue'
import TablePager from '@/components/common/TablePager.vue'
import { useBreakpoint } from '@/composables/useBreakpoint'
import SkeletonBlock from '@/components/common/SkeletonBlock.vue'
import type { ApiKeyRow, KeyCreateReq, QuotaUnit, QuotaWindow } from '@/api/types'

/** 更新写体：KeyCreateReq 冻结类型未含 enabled，但契约 §4.3 要求行内/编辑启用开关走 PUT enabled */
type KeyWriteReq = KeyCreateReq & { enabled?: boolean }

const keys = ref<ApiKeyRow[]>([])
const pageLoading = ref(false)
/** 列表加载失败信息（非空时展示失败态 + 重试，而不是空表格） */
const listError = ref('')
const router = useRouter()
const togglingSet = reactive(new Set<string>())
const deletingSet = reactive(new Set<string>())
const rotatingId = ref('')

// —— 搜索 + 客户端分页 ——
const searchText = ref('')
type StatusFilter = 'all' | 'enabled' | 'disabled' | 'expired'
const statusFilter = ref<StatusFilter>('all')
const currentPage = ref(1)
const pageSize = ref(10)
/** 断点：桌面完整列 / 平板隐藏配额与最近使用 / 窄屏卡片式三列 */
const { isMobile: isNarrow, isTablet } = useBreakpoint()

/** 窄屏操作列下拉菜单分发（桌面端仍是行内按钮） */
function onRowAction(command: string, row: ApiKeyRow) {
  if (command === 'edit') openEdit(row)
  else if (command === 'rotate') rotateKey(row)
  else if (command === 'copy') copyPrefix(row)
  else if (command === 'delete') removeKey(row)
}

const filteredKeys = computed<ApiKeyRow[]>(() => {
  const q = searchText.value.trim().toLowerCase()
  return keys.value.filter((r) => {
    if (q) {
      const name = (r.name || '').toLowerCase()
      const prefix = (r.prefix || '').toLowerCase()
      if (!name.includes(q) && !prefix.includes(q)) return false
    }
    if (statusFilter.value !== 'all') return keyStatus(r) === statusFilter.value
    return true
  })
})

/** 状态计数：过期优先（过期密钥即便 enabled 也不可用） */
function keyStatus(row: ApiKeyRow): 'expired' | 'disabled' | 'enabled' {
  if (row.expires_at && isExpired(row.expires_at)) return 'expired'
  return row.enabled ? 'enabled' : 'disabled'
}

const firstLoad = computed(() => pageLoading.value && keys.value.length === 0)

const statusFilters = computed(() => {
  const counts = { all: keys.value.length, enabled: 0, disabled: 0, expired: 0 }
  for (const r of keys.value) counts[keyStatus(r)]++
  return [
    { value: 'all' as const, label: '全部', count: counts.all },
    { value: 'enabled' as const, label: '启用', count: counts.enabled },
    { value: 'disabled' as const, label: '停用', count: counts.disabled },
    { value: 'expired' as const, label: '已过期', count: counts.expired },
  ]
})

const hasFilter = computed(() => searchText.value.trim() !== '' || statusFilter.value !== 'all')

function clearFilters() {
  searchText.value = ''
  statusFilter.value = 'all'
}

function modelsSummary(row: ApiKeyRow): string {
  const models = row.models ?? []
  if (!models.length) return '全部模型'
  return models.length > 2 ? `${models.slice(0, 2).join(' · ')} +${models.length - 2}` : models.join(' · ')
}

const pagedKeys = computed<ApiKeyRow[]>(() => {
  const start = (currentPage.value - 1) * pageSize.value
  return filteredKeys.value.slice(start, start + pageSize.value)
})

watch([searchText, statusFilter], () => {
  currentPage.value = 1
})
watch(pageSize, () => {
  currentPage.value = 1
})
// 删除 / 刷新后数据变少时回退页码
watch(filteredKeys, (list) => {
  const maxPage = Math.max(1, Math.ceil(list.length / pageSize.value))
  if (currentPage.value > maxPage) currentPage.value = maxPage
})

// —— 弹窗状态 ——
const dialogVisible = ref(false)
/** 低频分组：透传授权 / 调试记录，默认收起 */
const advancedOpen = ref<string[]>([])
const saving = ref(false)
const isEdit = ref(false)
const editingRow = ref<ApiKeyRow | null>(null)
const secretKey = ref('')

const QUOTA_UNIT_OPTIONS = (Object.keys(QUOTA_UNIT_LABELS) as QuotaUnit[]).map((v) => ({
  value: v,
  label: QUOTA_UNIT_LABELS[v],
}))
const QUOTA_WINDOW_OPTIONS = (Object.keys(QUOTA_WINDOW_LABELS) as QuotaWindow[]).map((v) => ({
  value: v,
  label: QUOTA_WINDOW_LABELS[v],
}))

interface FormState {
  name: string
  enabled: boolean
  modelsText: string
  modelsClear: boolean
  rpm: number | null
  tpm: number | null
  quota_limit: number | null
  quota_unit: QuotaUnit | null
  quota_window: QuotaWindow | null
  quotaClear: boolean
  allow_upstream_passthrough: boolean
  passthroughText: string
  passthroughClear: boolean
  debug_enabled: boolean
  debug_expires_at: string | null
  expires_at: string | null
  expiresClear: boolean
}

function defaultForm(): FormState {
  return {
    name: '',
    enabled: true,
    modelsText: '',
    modelsClear: false,
    rpm: null,
    tpm: null,
    quota_limit: null,
    quota_unit: 'tokens',
    quota_window: 'monthly',
    quotaClear: false,
    allow_upstream_passthrough: false,
    passthroughText: '',
    passthroughClear: false,
    debug_enabled: false,
    debug_expires_at: null,
    expires_at: null,
    expiresClear: false,
  }
}

const form = reactive<FormState>(defaultForm())
const formRef = ref<FormInstance>()

// 用量上限：限值存在时必须同时选择单位与窗口（内联报错定位于该字段）
const rules: FormRules = {
  quota_limit: [
    {
      validator: (_rule, _value, callback) => {
        if (form.quotaClear) {
          callback()
          return
        }
        const limit = form.quota_limit
        if (limit != null && !Number.isNaN(limit) && (!form.quota_unit || !form.quota_window)) {
          callback(new Error('设置用量上限时必须同时选择单位与窗口'))
          return
        }
        callback()
      },
      trigger: 'change',
    },
  ],
}

// —— 脏表单防丢（仅新建/编辑表单态参与；secretKey 展示态通过 props 禁用关闭）——
const { snapshot, disarm, confirmClose, confirmThen } = useDirtyGuard(() => form)

watch(
  () => form.modelsClear,
  (v) => {
    if (v) form.modelsText = ''
  },
)
watch(
  () => form.expiresClear,
  (v) => {
    if (v) form.expires_at = null
  },
)
watch(
  () => form.passthroughClear,
  (v) => {
    if (v) form.passthroughText = ''
  },
)
watch(
  () => form.quotaClear,
  (v) => {
    if (v) {
      form.quota_limit = null
      form.quota_unit = null
      form.quota_window = null
    }
  },
)

const dialogTitle = computed(() => {
  if (secretKey.value) return '完整密钥'
  return isEdit.value ? '编辑密钥' : '新建密钥'
})

/** 展示完整 Key（创建/轮换成功）时禁止 X / Esc 关闭，只能点「我已保存」 */
const showingSecret = computed(() => !!secretKey.value)

async function loadKeys() {
  pageLoading.value = true
  try {
    keys.value = await keyApi.list()
    listError.value = ''
  } catch (e) {
    listError.value = errMsg(e)
    ElMessage.error(errMsg(e))
  } finally {
    pageLoading.value = false
  }
}

onMounted(loadKeys)

// —— 表格列辅助 ——
function rowName(row: ApiKeyRow): string {
  return row.name && row.name.trim() ? row.name.trim() : '(未命名)'
}

function isExpired(iso: string): boolean {
  const d = dayjs(iso)
  return d.isValid() && d.isBefore(dayjs())
}

/** 禁止选择今天之前的日期（编辑回填的既有过去值不受影响，仅限制新选择） */
function disablePastDate(date: Date): boolean {
  const today = new Date()
  today.setHours(0, 0, 0, 0)
  return date.getTime() < today.getTime()
}

function rateText(row: ApiKeyRow): string {
  const parts: string[] = []
  if (row.rpm != null) parts.push(`RPM ${fmtInt(row.rpm)}`)
  if (row.tpm != null) parts.push(`TPM ${fmtTokens(row.tpm)}`)
  return parts.length ? parts.join(' · ') : '—'
}

function quotaText(row: ApiKeyRow): string {
  const unit = row.quota_unit ? QUOTA_UNIT_LABELS[row.quota_unit] : ''
  const win = row.quota_window ? QUOTA_WINDOW_LABELS[row.quota_window] : ''
  // Token 上限用 M/T 单位；成本上限按货币格式
  const value =
    row.quota_unit === 'tokens' ? fmtTokens(Number(row.quota_limit)) : fmtMoney(row.quota_limit)
  return `${value} ${unit} / ${win}`
}

// —— 行操作 ——
async function toggleEnabled(row: ApiKeyRow, val: boolean) {
  togglingSet.add(row.id)
  const body: KeyWriteReq = { enabled: val }
  try {
    const updated = await keyApi.update(row.id, body)
    Object.assign(row, updated)
    ElMessage.success(val ? '已启用' : '已禁用')
  } catch (e) {
    row.enabled = !val
    ElMessage.error(errMsg(e))
  } finally {
    togglingSet.delete(row.id)
  }
}

function parseLines(text: string): string[] {
  return text
    .split(/[\r\n,]+/)
    .map((s) => s.trim())
    .filter((s) => s.length > 0)
}

function copyPrefix(row: ApiKeyRow) {
  copyText(row.prefix, '已复制前缀')
}

async function removeKey(row: ApiKeyRow) {
  if (deletingSet.has(row.id)) return
  const ok = await confirmDanger({
    title: '删除密钥',
    message: `使用「${rowName(row)}」的请求会立刻全部失败，且无法恢复。`,
  })
  if (!ok) return
  deletingSet.add(row.id)
  try {
    await keyApi.remove(row.id)
    ElMessage.success('已删除')
    loadKeys()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    deletingSet.delete(row.id)
  }
}

async function rotateKey(row: ApiKeyRow) {
  const ok = await confirmDanger({
    title: '轮换密钥',
    message: `将为「${rowName(row)}」生成新密钥，旧密钥立刻失效，需同步更新所有客户端。`,
    confirmText: '确认轮换',
  })
  if (!ok) return
  rotatingId.value = row.id
  try {
    const resp = await keyApi.rotate(row.id)
    secretKey.value = resp.key
    isEdit.value = false
    editingRow.value = null
    dialogVisible.value = true
    ElMessage.success('密钥已轮换')
    loadKeys()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    rotatingId.value = ''
  }
}

// —— 弹窗打开 / 回填 ——
function openCreate() {
  isEdit.value = false
  editingRow.value = null
  secretKey.value = ''
  Object.assign(form, defaultForm())
  advancedOpen.value = []
  dialogVisible.value = true
  snapshot()
}

function openEdit(row: ApiKeyRow) {
  isEdit.value = true
  editingRow.value = row
  secretKey.value = ''
  const base = defaultForm()
  base.name = row.name
  base.enabled = row.enabled
  base.modelsText = row.models?.length ? row.models.join('\n') : ''
  base.rpm = row.rpm
  base.tpm = row.tpm
  base.quota_limit = row.quota_limit
  base.quota_unit = row.quota_unit ?? null
  base.quota_window = row.quota_window ?? null
  base.allow_upstream_passthrough = row.allow_upstream_passthrough
  base.passthroughText = row.passthrough_upstreams?.length ? row.passthrough_upstreams.join('\n') : ''
  base.debug_enabled = row.debug_enabled
  base.debug_expires_at = row.debug_expires_at ? dayjs(row.debug_expires_at).format('YYYY-MM-DD HH:mm:ss') : null
  base.expires_at = row.expires_at ? dayjs(row.expires_at).format('YYYY-MM-DD HH:mm:ss') : null
  Object.assign(form, base)
  advancedOpen.value = [
    ...(row.allow_upstream_passthrough ? ['passthrough'] : []),
    ...(row.debug_enabled ? ['debug'] : []),
  ]
  dialogVisible.value = true
  snapshot()
}

function onDialogClosed() {
  secretKey.value = ''
}

function handleBeforeClose(done: () => void) {
  // 完整 Key 展示态由 props 禁关，此处兜底直接放行（不参与脏表单守卫）
  if (showingSecret.value) {
    done()
    return
  }
  confirmClose(done)
}

async function handleCancel() {
  await confirmThen(() => {
    dialogVisible.value = false
  })
}

function closeSecret() {
  dialogVisible.value = false
  loadKeys()
}

// —— 提交 ——
function num(v: number | null | undefined): number | null {
  if (v == null || Number.isNaN(v)) return null
  return v
}

function buildBody(): KeyWriteReq {
  const body: KeyWriteReq = {}
  body.name = form.name.trim() || null
  if (isEdit.value) body.enabled = form.enabled

  if (form.modelsClear) {
    body.models = null
  } else {
    const arr = parseLines(form.modelsText)
    if (arr.length) body.models = arr
    else if (editingRow.value?.models?.length) body.models = [...editingRow.value.models]
    else body.models = null
  }

  body.rpm = num(form.rpm)
  body.tpm = num(form.tpm)

  if (form.quotaClear) {
    body.quota_limit = null
    body.quota_unit = null
    body.quota_window = null
  } else if (form.quota_limit != null && !Number.isNaN(form.quota_limit)) {
    body.quota_limit = form.quota_limit
    body.quota_unit = form.quota_unit
    body.quota_window = form.quota_window
  } else if (editingRow.value?.quota_limit != null) {
    body.quota_limit = editingRow.value.quota_limit
    body.quota_unit = editingRow.value.quota_unit
    body.quota_window = editingRow.value.quota_window
  } else {
    body.quota_limit = null
    body.quota_unit = null
    body.quota_window = null
  }

  body.allow_upstream_passthrough = form.allow_upstream_passthrough

  if (form.passthroughClear) {
    body.passthrough_upstreams = null
  } else {
    const arr = parseLines(form.passthroughText)
    if (arr.length) body.passthrough_upstreams = arr
    else if (editingRow.value?.passthrough_upstreams?.length) body.passthrough_upstreams = [...editingRow.value.passthrough_upstreams]
    else body.passthrough_upstreams = null
  }

  body.debug_enabled = form.debug_enabled
  body.debug_expires_at = form.debug_expires_at ? dayjs(form.debug_expires_at).toISOString() : null

  if (form.expiresClear) {
    body.expires_at = null
  } else if (form.expires_at) {
    body.expires_at = dayjs(form.expires_at).toISOString()
  } else if (editingRow.value?.expires_at) {
    body.expires_at = editingRow.value.expires_at
  } else {
    body.expires_at = null
  }

  return body
}

async function submit() {
  if (saving.value) return
  try {
    await formRef.value?.validate()
  } catch {
    return
  }
  saving.value = true
  try {
    const body = buildBody()
    if (isEdit.value && editingRow.value) {
      await keyApi.update(editingRow.value.id, body)
      ElMessage.success('密钥已更新')
      disarm()
      dialogVisible.value = false
    } else {
      const resp = await keyApi.create(body)
      secretKey.value = resp.key
      ElMessage.success('密钥已创建')
    }
    loadKeys()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    saving.value = false
  }
}

function copySecret() {
  copyText(secretKey.value, '已复制完整密钥')
}

// —— 一次性调用向导（创建/轮换成功后展示） ——
/** 网关调用地址：以浏览器当前 origin + 部署前缀为准（反代/子路径场景下即用户访问地址） */
const gatewayAddr = computed(() => gatewayBase())
const curlExample = computed(() =>
  [
    `curl ${gatewayAddr.value}/chat/completions \\`,
    `  -H "Authorization: Bearer ${secretKey.value}" \\`,
    `  -H "Content-Type: application/json" \\`,
    `  -d '{"model":"gpt-4o-mini","messages":[{"role":"user","content":"hi"}]}'`,
  ].join('\n'),
)

function copyCurl() {
  copyText(curlExample.value, '已复制调用示例')
}

/** 调用向导「去配置模型」：关闭弹窗并跳转模型页 */
function gotoModels() {
  dialogVisible.value = false
  router.push({ name: 'models', query: { tab: 'routes' } })
}
</script>

<style scoped>
/* 密钥列：前缀（唯一标识）在上，名称与配置在下 */
.key-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  min-width: 0;
}
.key-prefix {
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--nx-text);
  font-weight: 600;
  font-size: var(--nx-font-body);
  letter-spacing: 0.2px;
  cursor: pointer;
}
.key-prefix:hover {
  color: var(--nx-accent);
  text-decoration: underline dotted;
}
.key-title {
  margin-top: 2px;
  color: var(--nx-text-2);
  font-size: var(--nx-font-small);
  line-height: 1.4;
}
.key-meta {
  margin-top: 2px;
}

/* 手机：卡片列表 */
.key-cards {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.key-card {
  padding: 12px 14px;
  border: 1px solid var(--nx-border);
  border-radius: var(--nx-radius-lg);
  background: var(--nx-surface);
}
.key-card-head {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.key-card-head .spacer {
  flex: 1;
}
.key-card-title {
  margin-top: 6px;
  color: var(--nx-text-2);
  font-size: var(--nx-font-small);
}
.key-card-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 10px;
  margin-top: 6px;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.key-card-foot {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 10px;
  padding-top: 10px;
  border-top: 1px solid var(--nx-border-subtle);
}
.key-card-foot .spacer {
  flex: 1;
}

/* 首屏骨架：列宽贴近真实表格 */
.key-skeleton {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 8px 4px 4px;
}
.key-skeleton-row {
  display: flex;
  align-items: center;
  gap: 18px;
}
@media (max-width: 800px) {
  .key-meta .meta-item {
    white-space: normal;
  }
  /* 手机：骨架改纵向块，避免横向三块撑破 350px 容器 */
  .key-skeleton-row {
    flex-direction: column;
    align-items: stretch;
    gap: 8px;
  }
}
.rate-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
.date-field {
  width: 320px;
  max-width: 100%;
}
.rate-label {
  width: 44px;
  color: var(--el-text-color-regular);
  font-size: var(--nx-font-small);
}
.quota-select {
  width: 150px;
}
.secret-actions {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
.secret-desc {
  width: 100%;
}
.code {
  width: 100%;
  box-sizing: border-box;
  margin: 0;
  padding: 10px 12px;
  background: var(--el-fill-color-light);
  border: 1px solid var(--el-border-color-light);
  border-radius: var(--nx-radius);
  font-size: var(--nx-font-caption);
  line-height: 1.6;
  white-space: pre-wrap;
  word-break: break-all;
}

.advanced-collapse {
  margin-top: 16px;
  border-top: 1px solid var(--nx-border-subtle);
  border-bottom: none;
}
.collapse-title {
  font-weight: 600;
  color: var(--nx-text);
}
.collapse-hint {
  margin-left: 8px;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.advanced-collapse :deep(.el-collapse-item__header) {
  font-size: var(--nx-font-body);
}
</style>
