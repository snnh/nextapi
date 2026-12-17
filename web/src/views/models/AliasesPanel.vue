<template>
  <!-- 首次加载用骨架占位，已有数据后的刷新才走 loading 蒙层 -->
  <div class="section-body" v-loading="pageLoading && !firstLoad">
    <div class="page-head">
      <p class="page-desc">{{ MODEL_TAB_COPY.aliases.pageDesc }}</p>
      <div class="page-head-actions">
        <el-button type="primary" :icon="Plus" @click="openCreate()">新建别名</el-button>
      </div>
    </div>

    <ContextBar :items="contextItems" @clear="clearContext">
      <el-button
        v-if="contextModel"
        link
        type="primary"
        :icon="Operation"
        @click="gotoRoutesForContext"
      >
        查看模型路由
      </el-button>
    </ContextBar>

    <el-card shadow="never" class="section-card">
      <template #header>
        <div class="alias-list-head">
          <div class="alias-list-title">
            <span>模型别名</span>
            <span class="hint">{{ filteredItems.length }} / {{ items.length }} 个</span>
          </div>
          <div class="alias-list-tools">
            <el-input
              v-model="keyword"
              class="search-input"
              placeholder="搜索别名 / 实际模型"
              aria-label="搜索别名或实际模型"
              clearable
              :prefix-icon="Search"
            />
            <ListViewToggle v-model="listView" />
            <el-button
              :icon="Refresh"
              :circle="isNarrow"
              :title="isNarrow ? '刷新' : undefined"
              :aria-label="isNarrow ? '刷新' : undefined"
              @click="load"
            >
              <span v-if="!isNarrow">刷新</span>
            </el-button>
          </div>
        </div>
      </template>
      <!-- 首屏骨架：与列表行同构，避免整块 loading 蒙层造成跳动 -->
      <div v-if="firstLoad" class="alias-skeleton" aria-busy="true" aria-label="别名列表加载中">
        <div v-for="i in 5" :key="i" class="alias-skeleton-row">
          <div class="alias-skeleton-lines">
            <SkeletonBlock width="34%" height="15" />
            <SkeletonBlock width="22%" height="12" />
          </div>
          <SkeletonBlock width="18%" height="12" />
          <SkeletonBlock width="64px" height="24" radius="8px" />
        </div>
      </div>
      <ErrorState
        v-else-if="listError"
        title="别名列表加载失败"
        :message="listError"
        @retry="load"
      />
      <template v-else>
      <!-- 卡片视图：窄屏默认；宽屏可切换为卡片，别名与目标模型更易扫读 -->
      <div v-if="showCards" class="alias-cards">
        <EmptyState v-if="!pagedItems.length" :title="emptyTitle" :description="emptyText">
          <template #actions>
            <el-button type="primary" :icon="Plus" @click="openCreate()">新建别名</el-button>
          </template>
        </EmptyState>
        <article v-for="row in pagedItems" :key="row.id" class="alias-card">
          <div class="alias-card-head">
            <CopyText :text="row.alias" :truncate="20" />
            <el-switch
              v-model="row.enabled"
              size="small"
              :loading="togglingSet.has(row.id)"
              :aria-label="`启用别名 ${row.alias}`"
              @change="(val: boolean) => toggleEnabled(row, val)"
            />
          </div>
          <div class="alias-card-target">
            <span class="muted">→</span>
            <CopyText :text="row.model" :truncate="34" />
          </div>
          <div class="alias-card-meta">创建于 {{ fmtTime(row.created_at) }}</div>
          <div class="alias-card-foot">
            <el-button
              size="small"
              link
              type="primary"
              :aria-label="`查看模型 ${row.model} 的路由配置`"
              @click="gotoRoutes(row.model)"
            >
              查看路由
            </el-button>
            <span class="spacer" />
            <el-button size="small" @click="openEdit(row)">编辑</el-button>
            <el-button
              size="small"
              type="danger"
              :loading="deletingSet.has(row.id)"
              :disabled="deletingSet.has(row.id)"
              @click="remove(row)"
            >
              删除
            </el-button>
          </div>
        </article>
      </div>

      <el-table v-else :data="pagedItems" :row-key="(row: ModelAliasRow) => row.id" size="small">
        <template #empty>
          <EmptyState :title="emptyTitle" :description="emptyText">
            <template #actions>
              <el-button type="primary" :icon="Plus" @click="openCreate()">新建别名</el-button>
            </template>
          </EmptyState>
        </template>

        <el-table-column label="别名" :min-width="isNarrow ? 100 : 220">
          <template #default="{ row }">
            <CopyText :text="row.alias" :truncate="isNarrow ? 18 : 24" />
            <div v-if="isNarrow || isTablet" class="sub-line muted">→ {{ row.model }}</div>
          </template>
        </el-table-column>
        <el-table-column v-if="!isNarrow && !isTablet" label="实际模型" min-width="220">
          <template #default="{ row }">
            <CopyText :text="row.model" :truncate="24" />
          </template>
        </el-table-column>
        <el-table-column label="启用" :width="isNarrow ? 56 : 90" align="center">
          <template #default="{ row }">
            <el-switch
              v-model="row.enabled"
              :loading="togglingSet.has(row.id)"
              :aria-label="`启用别名 ${row.alias}`"
              @change="(val: boolean) => toggleEnabled(row, val)"
            />
          </template>
        </el-table-column>
        <el-table-column v-if="!isNarrow && !isTablet" label="创建时间" width="170">
          <template #default="{ row }">{{ fmtTime(row.created_at) }}</template>
        </el-table-column>
        <el-table-column
          label="操作"
          :width="isNarrow ? 76 : isTablet ? 88 : 178"
          :fixed="isNarrow || isTablet ? false : 'right'"
        >
          <template #default="{ row }">
            <el-dropdown
              v-if="isNarrow || isTablet"
              trigger="click"
              @command="(c: string) => onRowAction(c, row)"
            >
              <el-button size="small" :aria-label="`别名操作 ${row.alias}`">
                操作<el-icon class="el-icon--right"><ArrowDown /></el-icon>
              </el-button>
              <template #dropdown>
                <el-dropdown-menu>
                  <el-dropdown-item command="edit">编辑</el-dropdown-item>
                  <el-dropdown-item command="routes">查看模型路由</el-dropdown-item>
                  <el-dropdown-item command="delete" divided>删除</el-dropdown-item>
                </el-dropdown-menu>
              </template>
            </el-dropdown>
            <template v-else>
              <el-button link type="primary" @click="openEdit(row)">编辑</el-button>
              <el-button
                link
                type="primary"
                :title="`查看模型 ${row.model} 的路由配置`"
                :aria-label="`查看模型 ${row.model} 的路由配置`"
                @click="gotoRoutes(row.model)"
              >
                路由
              </el-button>
              <el-button
                link
                type="danger"
                :loading="deletingSet.has(row.id)"
                :disabled="deletingSet.has(row.id)"
                @click="remove(row)"
              >
                删除
              </el-button>
            </template>
          </template>
        </el-table-column>
      </el-table>
      <TablePager
        v-model:page="currentPage"
        v-model:size="pageSize"
        :total="filteredItems.length"
        :page-sizes="[10, 20, 50]"
      />
      </template>
    </el-card>

    <el-dialog
      v-model="dlg.visible"
      :title="dlg.isEdit ? '编辑别名' : '新建别名'"
      class="dlg"
      :close-on-click-modal="false"
      destroy-on-close
      :before-close="beforeClose"
    >
      <el-form
        ref="formRef"
        :model="dlg.form"
        :rules="rules"
        label-width="90px"
        @submit.prevent
        @keyup.enter="onFormKeyEnter"
      >
        <el-form-item label="实际模型" prop="model">
          <el-select
            v-model="dlg.form.model"
            class="w-full"
            filterable
            allow-create
            default-first-option
            clearable
            :loading="modelOptionsLoading"
            aria-label="实际模型"
            placeholder="选择要指向的模型"
          >
            <el-option v-for="m in modelSelectOptions" :key="m" :label="m" :value="m" />
          </el-select>
          <div class="hint w-full">
            <template v-if="modelOptionsError">
              模型列表加载失败：{{ modelOptionsError }}，仍可直接输入模型名。
              <el-button
                link
                type="primary"
                size="small"
                :loading="modelOptionsLoading"
                @click="loadModelOptions(true)"
              >
                重试
              </el-button>
            </template>
            <template v-else-if="!modelOptionsLoading && !modelOptions.length">
              暂无可用模型，请先在「模型路由」添加路由，或直接输入模型名。
              <el-button
                link
                type="primary"
                size="small"
                :loading="modelOptionsLoading"
                @click="loadModelOptions(true)"
              >
                刷新模型列表
              </el-button>
            </template>
            <template v-else>
              先选择模型本身，再为它设置调用方使用的别名。
              <el-button
                link
                type="primary"
                size="small"
                :loading="modelOptionsLoading"
                @click="loadModelOptions(true)"
              >
                刷新模型列表
              </el-button>
            </template>
          </div>
        </el-form-item>
        <el-form-item label="别名" prop="alias">
          <el-input
            v-model="dlg.form.alias"
            aria-label="别名"
            placeholder="调用方请求时使用的模型名，例如 fast-gpt"
          />
        </el-form-item>
        <el-form-item label="启用">
          <el-switch v-model="dlg.form.enabled" />
        </el-form-item>
        <div class="hint">
          别名需唯一，不能与现有路由重名，也不能指向另一个别名。
        </div>
      </el-form>
      <template #footer>
        <el-button @click="onCancel">取消</el-button>
        <el-button type="primary" :loading="saving" @click="save">保存</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ElMessage, type FormInstance, type FormRules } from 'element-plus'
import { ArrowDown, Operation, Plus, Refresh, Search } from '@element-plus/icons-vue'
import { aliasApi, routeApi, upstreamApi } from '@/api'
import { errMsg } from '@/api/http'
import { confirmDanger } from '@/utils/confirm'
import ContextBar, { type ContextBarItem } from '@/components/common/ContextBar.vue'
import CopyText from '@/components/common/CopyText.vue'
import TablePager from '@/components/common/TablePager.vue'
import ErrorState from '@/components/common/ErrorState.vue'
import EmptyState from '@/components/common/EmptyState.vue'
import SkeletonBlock from '@/components/common/SkeletonBlock.vue'
import ListViewToggle from '@/components/common/ListViewToggle.vue'
import { useDirtyGuard } from '@/composables/useDirtyGuard'
import type { AliasIn, ModelAliasRow } from '@/api/types'
import { fmtTime } from '@/utils/format'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { useListView } from '@/composables/useListView'
import { MODEL_TAB_COPY } from './modelCopy'

const items = ref<ModelAliasRow[]>([])
const pageLoading = ref(false)
/** 首屏加载（还没有任何数据）：用骨架占位替代整块 loading 蒙层 */
const firstLoad = computed(() => pageLoading.value && items.value.length === 0)
/** 列表加载失败信息（非空时展示失败态 + 重试，而不是空表格） */
const listError = ref('')
const route = useRoute()
const router = useRouter()
const saving = ref(false)
const togglingSet = reactive(new Set<string>())
const deletingSet = reactive(new Set<string>())

/** 窄屏/平板：隐藏次要列 + 操作列收成下拉菜单 */
const { isMobile: isNarrow, isTablet } = useBreakpoint()
const { viewMode: listView, isCard: showCards } = useListView('aliases')

/** 窄屏操作列下拉菜单分发（桌面端仍是行内链接按钮） */
function onRowAction(command: string, row: ModelAliasRow) {
  if (command === 'edit') openEdit(row)
  else if (command === 'routes') gotoRoutes(row.model)
  else if (command === 'delete') remove(row)
}

const formRef = ref<FormInstance>()
const dlg = reactive({
  visible: false,
  isEdit: false,
  id: '',
  form: { alias: '', model: '', enabled: true } as Required<AliasIn>,
})

const rules: FormRules = {
  model: [{ required: true, message: '请选择实际模型', trigger: 'change' }],
  alias: [{ required: true, message: '请输入别名', trigger: 'blur' }],
}

// —— 搜索与客户端分页 ——
const keyword = ref('')
const currentPage = ref(1)
const pageSize = ref(10)

/** 按别名 / 实际模型模糊过滤（不区分大小写） */
const filteredItems = computed<ModelAliasRow[]>(() => {
  const kw = keyword.value.trim().toLowerCase()
  if (!kw) return items.value
  return items.value.filter(
    (r) => r.alias.toLowerCase().includes(kw) || r.model.toLowerCase().includes(kw),
  )
})

/** 当前页数据（客户端分页） */
const pagedItems = computed<ModelAliasRow[]>(() => {
  const start = (currentPage.value - 1) * pageSize.value
  return filteredItems.value.slice(start, start + pageSize.value)
})

const emptyTitle = computed(() => (keyword.value.trim() ? '没有匹配的别名' : '还没有别名'))
const emptyText = computed(() =>
  keyword.value.trim()
    ? '换个关键词，或清空搜索后再试。'
    : '创建后，调用方就能用别名请求同一个模型。',
)

// 关键词变化时回到第一页
watch(keyword, () => {
  currentPage.value = 1
})

// 数据量 / 每页条数变化后，页码越界时收敛到末页
watch(
  () => [filteredItems.value.length, pageSize.value],
  () => {
    const max = Math.max(1, Math.ceil(filteredItems.value.length / pageSize.value))
    if (currentPage.value > max) currentPage.value = max
  },
)

// —— 实际模型选项：首次打开弹窗时按需拉取；优先选择已有模型，避免手动拼写 ——
const modelOptions = ref<string[]>([])
const modelOptionsError = ref('')
const modelOptionsLoading = ref(false)
let modelOptionsLoaded = false
let modelOptionsSeq = 0

/** 下拉展示项：已有选项 + 当前表单值（编辑旧别名或上下文预填时保证可见） */
const modelSelectOptions = computed<string[]>(() => {
  const set = new Set(modelOptions.value)
  const current = dlg.form.model.trim()
  if (current) set.add(current)
  return [...set].sort((a, b) => a.localeCompare(b))
})

/** 简单通配匹配（与后端路由规则一致：* 匹配任意字符） */
function patternMatches(pattern: string, model: string): boolean {
  if (!pattern.includes('*')) return pattern === model
  const parts = pattern.split('*')
  if (!model.startsWith(parts[0])) return false
  let pos = parts[0].length
  for (let i = 1; i < parts.length - 1; i++) {
    const part = parts[i]
    if (!part) continue
    const next = model.indexOf(part, pos)
    if (next < 0) return false
    pos = next + part.length
  }
  const tail = parts[parts.length - 1]
  return model.endsWith(tail) && model.length - tail.length >= pos
}

async function loadModelOptions(force = false) {
  if (modelOptionsLoaded && !force) return
  const seq = ++modelOptionsSeq
  modelOptionsLoading.value = true
  modelOptionsError.value = ''
  try {
    const [routesRes, upstreamsRes] = await Promise.allSettled([routeApi.list(), upstreamApi.list()])
    if (seq !== modelOptionsSeq) return
    // allSettled 不会 reject：必须显式检查失败分支，避免把拉取失败误当成「没有模型」
    if (routesRes.status === 'rejected') {
      modelOptionsError.value = errMsg(routesRes.reason)
      modelOptionsLoaded = false
      return
    }
    if (upstreamsRes.status === 'rejected') {
      modelOptionsError.value = errMsg(upstreamsRes.reason)
      modelOptionsLoaded = false
      return
    }
    const names = new Set<string>()
    for (const a of items.value) if (a.model) names.add(a.model)
    if (dlg.form.model.trim()) names.add(dlg.form.model.trim())
    const routes = routesRes.value
    const upstreams = upstreamsRes.value
    const upstreamMap = new Map(upstreams.map((u) => [u.id, u]))
    for (const r of routes) {
      if (!r.model_pattern.includes('*')) {
        // 非通配路由：对外模型名就是可直接指向的模型
        names.add(r.model_pattern)
        continue
      }
      // 通配路由：仅加入真正命中该通配的名称（覆盖模型名 / 上游缓存模型）
      const override = r.override_model?.trim()
      if (override && patternMatches(r.model_pattern, override)) names.add(override)
      for (const m of upstreamMap.get(r.upstream_id)?.models_cache ?? []) {
        if (m && patternMatches(r.model_pattern, m)) names.add(m)
      }
    }
    modelOptions.value = [...names].sort((a, b) => a.localeCompare(b))
    modelOptionsLoaded = true
  } catch (e) {
    // 选项不可用不影响手动输入；下次打开弹窗可重试
    modelOptionsError.value = errMsg(e)
    modelOptionsLoaded = false
  } finally {
    if (seq === modelOptionsSeq) modelOptionsLoading.value = false
  }
}

// —— 脏表单守卫：表单值变化需二次确认才关闭 ——
const dirtyGuard = useDirtyGuard(() => dlg.form)

/** 加载序号：刷新与保存/删除后重载并发时丢弃过期响应 */
let loadSeq = 0

async function load() {
  const seq = ++loadSeq
  pageLoading.value = true
  try {
    const rows = await aliasApi.list()
    if (seq !== loadSeq) return
    items.value = rows
    listError.value = ''
  } catch (e) {
    if (seq !== loadSeq) return
    listError.value = errMsg(e)
    ElMessage.error(errMsg(e))
  } finally {
    if (seq === loadSeq) pageLoading.value = false
  }
}

function openCreate(prefillModel?: string) {
  dlg.isEdit = false
  dlg.id = ''
  // 从模型路由 / 详情抽屉带入的模型名直接预填，少填一次也能避免拼错
  dlg.form = { alias: '', model: prefillModel ?? contextModel.value, enabled: true }
  dlg.visible = true
  void loadModelOptions()
  dirtyGuard.snapshot()
  nextTick(() => formRef.value?.clearValidate())
}

function openEdit(row: ModelAliasRow) {
  dlg.isEdit = true
  dlg.id = row.id
  dlg.form = { alias: row.alias, model: row.model, enabled: row.enabled }
  dlg.visible = true
  void loadModelOptions()
  dirtyGuard.snapshot()
  nextTick(() => formRef.value?.clearValidate())
}

async function save() {
  if (saving.value || !formRef.value) return
  try {
    await formRef.value.validate()
  } catch {
    return
  }
  saving.value = true
  try {
    if (dlg.isEdit) {
      await aliasApi.update(dlg.id, dlg.form)
    } else {
      await aliasApi.create(dlg.form)
    }
    ElMessage.success('已保存')
    dirtyGuard.disarm()
    dlg.visible = false
    await load()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    saving.value = false
  }
}

/** 点 X / 按 Esc / 点遮罩时：脏则弹确认再关闭（遮罩已由 close-on-click-modal 关闭） */
function beforeClose(done: () => void) {
  dirtyGuard.confirmClose(done)
}

/** 取消按钮：脏则弹确认再关闭 */
function onCancel() {
  dirtyGuard.confirmThen(() => {
    dlg.visible = false
  })
}

/** 表单内按 Enter 保存；排除下拉选择与 textarea 换行等输入场景 */
function onFormKeyEnter(e: KeyboardEvent) {
  const target = e.target as HTMLElement | null
  if (!target) return
  // 下拉打开时回车用于选中/创建候选项，不应直接提交
  if (target.closest('.el-select')) return
  if (target.tagName === 'TEXTAREA') return
  save()
}

async function toggleEnabled(row: ModelAliasRow, val: boolean) {
  togglingSet.add(row.id)
  try {
    await aliasApi.update(row.id, { alias: row.alias, model: row.model, enabled: val })
    ElMessage.success(val ? '已启用' : '已停用')
  } catch (e) {
    row.enabled = !val
    ElMessage.error(errMsg(e))
  } finally {
    togglingSet.delete(row.id)
  }
}

async function remove(row: ModelAliasRow) {
  // 行级 loading 防重入：确认与请求期间该行删除按钮均禁用
  deletingSet.add(row.id)
  try {
    const ok = await confirmDanger({
      title: '删除别名',
      message: `将删除别名「${row.alias}」→ 实际模型「${row.model}」的映射。使用该别名的客户端请求会立即失败（可改用实际模型名），该操作不可恢复。`,
    })
    if (!ok) return
    await aliasApi.remove(row.id)
    ElMessage.success('已删除')
    await load()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    deletingSet.delete(row.id)
  }
}

// —— 跨子页联动上下文：从模型路由带入的模型筛选 / 一键新增别名 ——
const contextModel = computed(() => {
  const raw = route.query.model
  return typeof raw === 'string' ? raw.trim() : ''
})
const contextItems = computed<ContextBarItem[]>(() =>
  contextModel.value ? [{ key: 'model', label: '模型', value: contextModel.value }] : [],
)
/** 上下文自动带入的搜索词；用户手动改写关键词时同步移除 URL 上下文 */
let appliedContextKeyword = ''

function applyAliasContext() {
  const model = contextModel.value
  if (!model) {
    if (appliedContextKeyword && keyword.value === appliedContextKeyword) keyword.value = ''
    appliedContextKeyword = ''
    return
  }
  if (keyword.value !== model) keyword.value = model
  appliedContextKeyword = model
  currentPage.value = 1
}

watch(contextModel, applyAliasContext, { immediate: true })

watch(keyword, (v) => {
  if (appliedContextKeyword && v !== appliedContextKeyword) {
    appliedContextKeyword = ''
    removeQueryKey('model')
  }
})

function removeQueryKey(key: string) {
  if (!(key in route.query)) return
  const q: Record<string, string> = {}
  for (const [k, v] of Object.entries(route.query)) {
    const val = Array.isArray(v) ? v[0] : v
    if (k !== key && typeof val === 'string' && val !== '') q[k] = val
  }
  router.replace({ query: q })
}

function clearContext(key: string) {
  if (key !== 'model') return
  appliedContextKeyword = ''
  keyword.value = ''
  removeQueryKey('model')
}

function gotoRoutes(model: string) {
  if (!model) return
  router.push({ name: 'models', query: { tab: 'routes', model } })
}

function gotoRoutesForContext() {
  if (contextModel.value) gotoRoutes(contextModel.value)
}

// 从模型详情点击「新增别名」：?tab=aliases&model=xxx&new=1 自动打开已预填模型的新建弹窗
watch(
  () => route.query.new,
  (raw) => {
    if (raw !== '1') return
    const model = contextModel.value
    removeQueryKey('new')
    openCreate(model)
  },
  { immediate: true },
)

onMounted(load)

</script>

<style scoped>
.alias-list-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--nx-space-3);
  flex-wrap: wrap;
}
.alias-list-title {
  display: flex;
  align-items: baseline;
  gap: var(--nx-space-2);
  color: var(--nx-text);
  font-weight: 600;
}
.alias-list-tools {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  flex-wrap: wrap;
}
@media (max-width: 839px) {
  .alias-list-head {
    align-items: stretch;
  }
  .alias-list-tools {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    width: 100%;
  }
  .alias-list-tools .search-input {
    grid-column: 1 / -1;
    width: 100%;
  }
}

/* 首屏骨架：与列表行同构 */
.alias-skeleton {
  display: flex;
  flex-direction: column;
}
.alias-skeleton-row {
  display: flex;
  align-items: center;
  gap: 18px;
  padding: 13px 4px;
  border-bottom: 1px solid var(--nx-border-subtle);
}
.alias-skeleton-row:last-child {
  border-bottom: 0;
}
.alias-skeleton-lines {
  display: flex;
  flex: 1;
  min-width: 0;
  flex-direction: column;
  gap: 6px;
}

/* 窄屏折到别名下方的实际模型名 */
.alias-cards {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.alias-card {
  padding: var(--nx-space-3) var(--nx-space-4);
  border: 1px solid var(--nx-card-subtle-border);
  border-radius: var(--nx-radius-md);
  background: var(--nx-card-subtle-bg);
}
.alias-card-head {
  display: flex;
  align-items: center;
  gap: 8px;
}
.alias-card-target {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 6px;
  color: var(--nx-text-2);
  font-size: var(--nx-font-small);
  min-width: 0;
}
.alias-card-meta {
  margin-top: 4px;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.alias-card-foot {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 10px;
  padding-top: 10px;
  border-top: 1px solid var(--nx-border-subtle);
}
.alias-card-foot .spacer {
  flex: 1;
}

@media (min-width: 1100px) {
  .alias-cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(420px, 1fr));
    align-items: start;
  }
}
</style>
