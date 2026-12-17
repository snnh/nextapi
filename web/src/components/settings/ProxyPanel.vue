<template>
  <div class="proxy-panel">
    <!-- 说明默认收起：一行摘要 + 展开全文（原文只在需要排查时看） -->
    <div class="proxy-note card-subtle">
      <div class="proxy-note-head">
        <el-icon class="proxy-note-icon"><InfoFilled /></el-icon>
        <span class="proxy-note-summary">
          系统默认代理：<b class="mono">{{ defaultProxyLabel }}</b>
        </span>
        <el-button link type="primary" size="small" @click="noteOpen = !noteOpen">
          {{ noteOpen ? '收起说明' : '说明' }}
        </el-button>
      </div>
      <el-collapse-transition>
        <div v-show="noteOpen" class="proxy-note-body">
          默认代理在「运行参数 → 代理（全局）」的 <span class="mono">proxy.default_proxy_id</span> 配置。
          各场景的 <span class="mono">use_proxy</span> 与 <span class="mono">proxy_id</span>（供应商请求、GitHub 更新检查、
          FX 拉取、价格 URL 导入、媒体下载）在「运行参数」对应分组内配置。代理自身
          <span class="mono">no_proxy</span> 与全局 <span class="mono">proxy.no_proxy</span> 取并集，命中即直连。
          <div class="proxy-note-jump">
            <el-button link type="primary" size="small" @click="emit('goto-runtime')">
              前往运行参数修改 →
            </el-button>
          </div>
        </div>
      </el-collapse-transition>
    </div>

    <div class="toolbar">
      <el-button type="primary" :icon="Plus" @click="openCreate">新建代理</el-button>
      <el-input
        v-model="keyword"
        :prefix-icon="Search"
        aria-label="按名称或主机地址过滤代理"
        placeholder="按名称 / host 过滤"
        clearable
        class="search-input"
      />
      <div class="spacer" />
      <ListViewToggle v-model="listView" />
      <el-button
        :icon="Refresh"
        :loading="loading"
        title="刷新代理列表"
        aria-label="刷新代理列表"
        @click="load"
      >
        刷新
      </el-button>
    </div>

    <el-card shadow="never" class="section-card">
      <ErrorState v-if="listError" :message="`代理列表加载失败：${listError}`" @retry="load" />
      <!-- 卡片视图：窄屏默认；宽屏可切换，代理地址、认证与直连名单更集中 -->
      <div v-else-if="showCards" v-loading="loading" class="proxy-cards">
        <EmptyState
          v-if="!filtered.length && !loading"
          announce
          :title="keyword.trim() ? '无匹配的代理' : '暂无代理'"
        >
          <template v-if="!keyword.trim()" #actions>
            <el-button type="primary" :icon="Plus" @click="openCreate">新建代理</el-button>
          </template>
        </EmptyState>
        <article v-for="row in filtered" :key="row.id" class="proxy-card card-subtle">
          <div class="proxy-card-head">
            <div class="proxy-card-name">{{ row.name }}</div>
            <el-tag :type="kindType(row.kind)" size="small" effect="plain">{{ row.kind }}</el-tag>
            <el-switch
              :model-value="row.enabled"
              size="small"
              :loading="toggling.has(row.id)"
              :aria-label="`启用代理 ${row.name}`"
              @update:model-value="(v: boolean) => toggleEnabled(row, v)"
            />
          </div>
          <div class="proxy-card-addr mono">{{ row.host }}:{{ row.port }}</div>
          <div class="proxy-card-meta">
            <span v-if="row.username">用户 {{ row.username }}</span>
            <span>{{ row.has_password ? '已设密码' : '无密码' }}</span>
            <span>{{ row.enabled ? '启用中' : '已禁用' }}</span>
          </div>
          <div v-if="row.no_proxy.length" class="proxy-card-meta proxy-card-noproxy">
            <span>直连</span>
            <el-tag v-for="(t, i) in showNoProxy(row)" :key="i" size="small" effect="plain">{{ t }}</el-tag>
            <span v-if="row.no_proxy.length > 3" class="muted">+{{ row.no_proxy.length - 3 }}</span>
          </div>
          <div class="proxy-card-foot">
            <span class="spacer" />
            <el-button size="small" :loading="testing.has(row.id)" @click="test(row)">测试</el-button>
            <el-button size="small" @click="openEdit(row)">编辑</el-button>
            <el-button
              size="small"
              type="danger"
              :loading="deleting.has(row.id)"
              :disabled="deleting.has(row.id)"
              @click="remove(row)"
            >删除</el-button>
          </div>
        </article>
      </div>

      <el-table v-else :data="filtered" v-loading="loading" size="small">
        <template #empty>
          <EmptyState
            v-if="!loading"
            announce
            :title="keyword.trim() ? '无匹配的代理' : '暂无代理'"
          />
        </template>
        <el-table-column prop="name" label="名称" :min-width="isNarrow ? 100 : 160" :show-overflow-tooltip="!isNarrow">
          <template #default="{ row }">
            {{ row.name }}
            <div v-if="isNarrow" class="sub-line muted">
              {{ row.kind }} · <span class="mono">{{ row.host }}:{{ row.port }}</span>
            </div>
          </template>
        </el-table-column>
        <el-table-column v-if="!isNarrow" label="类型" width="100" align="center">
          <template #default="{ row }">
            <el-tag :type="kindType(row.kind)" size="small" effect="plain">{{ row.kind }}</el-tag>
          </template>
        </el-table-column>
        <el-table-column v-if="!isNarrow" label="地址" min-width="150">
          <template #default="{ row }">
            <span class="mono">{{ row.host }}:{{ row.port }}</span>
          </template>
        </el-table-column>
        <el-table-column v-if="!isNarrow && !isTablet && !isDense" label="用户名" min-width="120">
          <template #default="{ row }">
            <span v-if="row.username" class="mono">{{ row.username }}</span>
            <span v-else class="muted">—</span>
          </template>
        </el-table-column>
        <el-table-column v-if="!isNarrow && !isTablet && !isDense" label="密码" width="110" align="center">
          <template #default="{ row }">
            <el-tag v-if="row.has_password" type="success" size="small" effect="plain">已设密码</el-tag>
            <span v-else class="muted">—</span>
          </template>
        </el-table-column>
        <el-table-column v-if="!isNarrow && !isTablet && !isDense" label="直连名单" min-width="170">
          <template #default="{ row }">
            <template v-if="row.no_proxy.length">
              <span class="tag-group">
                <el-tag v-for="(t, i) in showNoProxy(row)" :key="i" size="small" effect="plain">{{ t }}</el-tag>
              </span>
              <el-tooltip v-if="row.no_proxy.length > 3" placement="top">
                <template #content>
                  <div v-for="(t, i) in row.no_proxy" :key="i" class="tip-item">{{ t }}</div>
                </template>
                <el-tag size="small" type="info" effect="plain">+{{ row.no_proxy.length - 3 }}</el-tag>
              </el-tooltip>
            </template>
            <span v-else class="muted">—</span>
          </template>
        </el-table-column>
        <el-table-column label="启用" :width="isNarrow ? 56 : 80" align="center">
          <template #default="{ row }">
            <el-switch
              :model-value="row.enabled"
              :loading="toggling.has(row.id)"
              :aria-label="`启用代理 ${row.name}`"
              @update:model-value="(v: boolean) => toggleEnabled(row, v)"
            />
          </template>
        </el-table-column>
        <!-- 操作列：窄屏不再 fixed（200px 固定列会挤掉名称），按钮收进下拉菜单 -->
        <el-table-column
          label="操作"
          :width="isNarrow ? 76 : isTablet ? 88 : 190"
          :fixed="isNarrow || isTablet ? false : 'right'"
        >
          <template #default="{ row }">
            <el-dropdown
              v-if="isNarrow || isTablet"
              trigger="click"
              @command="(c: string) => onRowAction(c, row)"
            >
              <el-button size="small" :aria-label="`代理「${row.name}」的操作`">
                操作<el-icon class="el-icon--right" aria-hidden="true"><ArrowDown /></el-icon>
              </el-button>
              <template #dropdown>
                <el-dropdown-menu>
                  <el-dropdown-item command="test">测试连通</el-dropdown-item>
                  <el-dropdown-item command="edit">编辑</el-dropdown-item>
                  <el-dropdown-item command="delete" divided>删除</el-dropdown-item>
                </el-dropdown-menu>
              </template>
            </el-dropdown>
            <template v-else>
              <el-tooltip content="探测地址为运行参数 proxy.probe_url（系统设置-运行参数-代理）" placement="top">
                <el-button size="small" :loading="testing.has(row.id)" @click="test(row)">测试</el-button>
              </el-tooltip>
              <el-button size="small" @click="openEdit(row)">编辑</el-button>
              <el-button
                size="small"
                type="danger"
                :loading="deleting.has(row.id)"
                :disabled="deleting.has(row.id)"
                @click="remove(row)"
              >
                删除
              </el-button>
            </template>
          </template>
        </el-table-column>
      </el-table>
      <div v-if="!showCards && isDense && !isNarrow" class="hint table-note">
        当前宽度已收起用户名、密码与直连名单；编辑代理时可查看完整配置。
      </div>
    </el-card>

    <el-dialog
      v-model="dlg.visible"
      :title="dlg.isEdit ? '编辑代理' : '新建代理'"
      class="dlg"
      :close-on-click-modal="false"
      :before-close="beforeProxyClose"
      destroy-on-close
    >
      <el-form ref="formRef" :model="dlg.form" :rules="rules" label-width="90px" @submit.prevent>
        <el-form-item label="名称" prop="name">
          <el-input v-model="dlg.form.name" placeholder="代理名称（唯一）" clearable />
        </el-form-item>
        <el-form-item label="类型" prop="kind">
          <el-select class="w-full" v-model="dlg.form.kind">
            <el-option v-for="k in PROXY_KINDS" :key="k.value" :value="k.value" :label="k.label" />
          </el-select>
        </el-form-item>
        <el-form-item label="主机" prop="host">
          <el-input v-model="dlg.form.host" placeholder="如 proxy.example.com" clearable />
        </el-form-item>
        <el-form-item label="端口" prop="port">
          <el-input-number class="w-200" v-model="dlg.form.port" :min="1" :max="65535" :controls-position="'right'" />
        </el-form-item>
        <el-form-item label="用户名">
          <el-input v-model="dlg.form.username" placeholder="（可选）" clearable />
        </el-form-item>
        <el-form-item label="密码">
          <div v-if="dlg.isEdit" class="pwd-block">
            <el-input
              v-model="dlg.form.password"
              type="password"
              show-password
              autocomplete="new-password"
              data-lpignore="true"
              data-1p-ignore
              :placeholder="dlg.form.hasPassword ? '留空保持不变' : '（可选）'"
              clearable
            />
            <el-checkbox v-model="dlg.form.clearPassword">清除密码（提交空串）</el-checkbox>
          </div>
          <el-input
            v-else
            v-model="dlg.form.password"
            type="password"
            show-password
            autocomplete="new-password"
            data-lpignore="true"
            data-1p-ignore
            placeholder="（可选）"
            clearable
          />
        </el-form-item>
        <el-form-item label="直连名单">
          <div class="tags-editor">
            <el-tag effect="plain" v-for="(t, i) in dlg.form.no_proxy" :key="i" closable size="small" @close="removeTag(i)">{{ t }}</el-tag>
            <el-input
              v-model="noProxyInput"
              aria-label="添加直连名单条目"
              placeholder="域名/CIDR/*后缀 回车添加"
              size="small"
              class="tag-input"
              @keyup.enter="addTag"
            />
          </div>
          <div class="hint">与全局 proxy.no_proxy 取并集命中即直连。</div>
        </el-form-item>
        <el-form-item label="启用">
          <el-switch v-model="dlg.form.enabled" aria-label="启用代理" />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="cancelProxyEdit">取消</el-button>
        <el-button type="primary" :loading="saving" @click="submit">保存</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<script setup lang="ts">
import EmptyState from '@/components/common/EmptyState.vue'
import ErrorState from '@/components/common/ErrorState.vue'
import ListViewToggle from '@/components/common/ListViewToggle.vue'
import { computed, onMounted, reactive, ref } from 'vue'
import { ElMessage, ElMessageBox, type FormInstance, type FormRules } from 'element-plus'
import { Plus, ArrowDown, InfoFilled, Refresh, Search } from '@element-plus/icons-vue'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { useListView } from '@/composables/useListView'
import { proxyApi } from '@/api'
import { errMsg } from '@/api/http'
import { PROXY_KINDS } from '@/utils/consts'
import { confirmDanger } from '@/utils/confirm'
import { useDirtyGuard } from '@/composables/useDirtyGuard'
import type { ProxyIn, ProxyOut, SettingItem } from '@/api/types'

const props = defineProps<{ settings: SettingItem[] }>()
const emit = defineEmits<{ (e: 'goto-runtime'): void }>()

const proxies = ref<ProxyOut[]>([])
const loading = ref(false)
/** 加载失败原因：非空时渲染 ErrorState（带重试），不落到「暂无代理」空态 */
const listError = ref('')
const saving = ref(false)
const toggling = reactive(new Set<string>())

/** 窄屏卡片；平板/密集宽度隐藏次要列，操作列收成下拉菜单 */
const { isMobile: isNarrow, isTablet, isDense } = useBreakpoint()
const { viewMode: listView, isCard: showCards } = useListView('proxies')

/** 窄屏操作列下拉菜单分发（桌面端仍是行内按钮） */
function onRowAction(command: string, row: ProxyOut) {
  if (command === 'test') test(row)
  else if (command === 'edit') openEdit(row)
  else if (command === 'delete') void remove(row)
}
const testing = reactive(new Set<string>())
const deleting = reactive(new Set<string>())
// 列表搜索关键字（按名称 / host 客户端过滤）
const keyword = ref('')

const formRef = ref<FormInstance>()

/** 按名称 / host 客户端过滤后的展示数据 */
const filtered = computed(() => {
  const kw = keyword.value.trim().toLowerCase()
  if (!kw) return proxies.value
  return proxies.value.filter(
    (p) => p.name.toLowerCase().includes(kw) || p.host.toLowerCase().includes(kw),
  )
})

function kindType(kind: string): 'primary' | 'success' | 'warning' | 'info' {
  if (kind === 'https') return 'success'
  if (kind === 'socks5') return 'warning'
  if (kind === 'http') return 'primary'
  return 'info'
}

const defaultProxyId = computed(() => {
  const it = props.settings.find((s) => s.key === 'proxy.default_proxy_id')
  return it ? String(it.value ?? '') : ''
})
/** 顶部说明默认收起，只在需要时展开全文 */
const noteOpen = ref(false)

const defaultProxyLabel = computed(() => {
  if (!defaultProxyId.value) return '未设置（直连）'
  const match = proxies.value.find((p) => p.id === defaultProxyId.value)
  return match ? `${match.name}（${match.kind}://${match.host}:${match.port}）` : defaultProxyId.value
})

/** 加载序号：手动刷新与操作后刷新并发时丢弃过期响应 */
let loadSeq = 0

async function load() {
  const seq = ++loadSeq
  loading.value = true
  try {
    const rows = await proxyApi.list()
    if (seq !== loadSeq) return
    proxies.value = rows
    listError.value = ''
  } catch (e) {
    if (seq !== loadSeq) return
    listError.value = errMsg(e)
    ElMessage.error(errMsg(e))
  } finally {
    if (seq === loadSeq) loading.value = false
  }
}

function showNoProxy(row: ProxyOut): string[] {
  return row.no_proxy.slice(0, 3)
}

async function toggleEnabled(row: ProxyOut, val: boolean) {
  toggling.add(row.id)
  try {
    const body: ProxyIn = {
      name: row.name,
      host: row.host,
      kind: row.kind,
      port: row.port,
      username: row.username,
      no_proxy: [...row.no_proxy],
      enabled: val,
    }
    const updated = await proxyApi.update(row.id, body)
    Object.assign(row, updated)
    ElMessage.success(val ? '已启用' : '已禁用')
  } catch (e) {
    row.enabled = !val
    ElMessage.error(errMsg(e))
  } finally {
    toggling.delete(row.id)
  }
}

async function test(row: ProxyOut) {
  testing.add(row.id)
  try {
    const r = await proxyApi.test(row.id)
    if (r.ok) {
      const st = r.status != null ? `HTTP ${r.status}` : 'HTTP OK'
      const lat = r.latency_ms != null ? ` · ${r.latency_ms} ms` : ''
      ElMessage.success(`连通正常 ${st}${lat}`)
    } else {
      ElMessage.error(r.error || '测试失败')
    }
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    testing.delete(row.id)
  }
}

async function remove(row: ProxyOut) {
  if (deleting.has(row.id)) return // 防重复删除
  deleting.add(row.id)
  const ok = await confirmDanger({
    title: '删除代理',
    message: `将删除代理「${row.name}」。使用该代理的上游与更新检查会回退直连（或失去网络出口），该操作不可恢复。`,
  })
  if (!ok) {
    deleting.delete(row.id)
    return
  }
  try {
    await proxyApi.remove(row.id)
    ElMessage.success('已删除')
    proxies.value = proxies.value.filter((p) => p.id !== row.id)
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    deleting.delete(row.id)
  }
}

// —— 弹窗 ——
interface ProxyForm {
  name: string
  kind: string
  host: string
  port: number
  username: string
  password: string
  hasPassword: boolean
  clearPassword: boolean
  no_proxy: string[]
  enabled: boolean
}

function defaultForm(): ProxyForm {
  return {
    name: '',
    kind: 'http',
    host: '',
    port: 8080,
    username: '',
    password: '',
    hasPassword: false,
    clearPassword: false,
    no_proxy: [],
    enabled: true,
  }
}

const dlg = reactive({ visible: false, isEdit: false, id: '', form: defaultForm() })
/** 关闭前守卫：代理表单较长，Esc/X/取消时提示未保存修改 */
const dirty = useDirtyGuard(() => dlg.form)
function beforeProxyClose(done: () => void) {
  dirty.confirmClose(done)
}
function cancelProxyEdit() {
  void dirty.confirmThen(() => {
    dlg.visible = false
  })
}
const noProxyInput = ref('')

const rules: FormRules = {
  name: [{ required: true, message: '请输入代理名称', trigger: 'blur' }],
  host: [{ required: true, message: '请输入主机地址', trigger: 'blur' }],
  port: [
    { required: true, message: '请输入端口', trigger: 'blur' },
    {
      validator: (_r, v: number, cb) => {
        if (v == null || v < 1 || v > 65535) return cb(new Error('端口需在 1-65535 之间'))
        cb()
      },
      trigger: 'blur',
    },
  ],
}

function openCreate() {
  dlg.isEdit = false
  dlg.id = ''
  dlg.form = defaultForm()
  noProxyInput.value = ''
  dlg.visible = true
  dirty.snapshot()
}

function openEdit(row: ProxyOut) {
  dlg.isEdit = true
  dlg.id = row.id
  dlg.form = {
    name: row.name,
    kind: row.kind,
    host: row.host,
    port: row.port,
    username: row.username ?? '',
    password: '',
    hasPassword: row.has_password,
    clearPassword: false,
    no_proxy: [...row.no_proxy],
    enabled: row.enabled,
  }
  noProxyInput.value = ''
  dlg.visible = true
  dirty.snapshot()
}

const IPV4_RE = /^(?:\d{1,3}\.){3}\d{1,3}$/
// 域名 / host 名：段内字母数字开头结尾，可含 - 与内部 _；可选 *. 前缀通配
const HOST_RE = /^(?:\*\.)?(?:[A-Za-z0-9_](?:[A-Za-z0-9_-]{0,61}[A-Za-z0-9_])?\.)*[A-Za-z0-9_](?:[A-Za-z0-9_-]{0,61}[A-Za-z0-9_])?$/

/** no_proxy 单项宽松校验：host/域名（可 *. 通配）、IPv4/CIDR、IPv6（含 [] 与 CIDR） */
function isValidNoProxyEntry(raw: string): boolean {
  const v = raw.trim()
  if (!v || v.length > 253 || /\s/.test(v)) return false
  const slashIdx = v.indexOf('/')
  if (slashIdx !== -1) {
    // CIDR：前缀须为数字，网段须为 IPv4 或含冒号的 IPv6
    const net = v.slice(0, slashIdx)
    const prefix = v.slice(slashIdx + 1)
    if (!/^\d+$/.test(prefix)) return false
    const p = Number(prefix)
    if (net.includes(':')) return p <= 128 && /^[0-9A-Fa-f:.]+$/.test(net.replace(/[[\]]/g, ''))
    return p <= 32 && IPV4_RE.test(net)
  }
  if (v.includes(':')) {
    // 宽松 IPv6（可带 []），仅允许十六进制、冒号与点
    return /^\[?[0-9A-Fa-f:.]+\]?$/.test(v)
  }
  return HOST_RE.test(v)
}

function addTag() {
  const v = noProxyInput.value.trim()
  if (!v) return
  if (!isValidNoProxyEntry(v)) {
    // 非法格式即时提示：不添加也不清空输入，便于就地修改
    ElMessage.warning('格式不合法：仅支持 host/域名（可带 *. 通配）、IPv4/CIDR、IPv6')
    return
  }
  if (!dlg.form.no_proxy.includes(v)) dlg.form.no_proxy.push(v)
  noProxyInput.value = ''
}

function removeTag(idx: number) {
  dlg.form.no_proxy.splice(idx, 1)
}

function buildBody(): ProxyIn {
  const body: ProxyIn = {
    name: dlg.form.name.trim(),
    kind: dlg.form.kind,
    host: dlg.form.host.trim(),
    port: dlg.form.port,
    username: dlg.form.username.trim() || null,
    no_proxy: [...dlg.form.no_proxy],
    enabled: dlg.form.enabled,
  }
  if (dlg.isEdit) {
    if (dlg.form.clearPassword) body.password = ''
    else if (dlg.form.password && dlg.form.password !== '***') body.password = dlg.form.password
  } else if (dlg.form.password) {
    body.password = dlg.form.password
  }
  return body
}

async function submit() {
  if (!formRef.value || saving.value) return
  try {
    await formRef.value.validate()
  } catch {
    return
  }
  // 编辑态勾选「清除密码」属破坏性操作：提交前确认一次
  if (dlg.isEdit && dlg.form.clearPassword) {
    try {
      await ElMessageBox.confirm(
        '将清除该代理已设置的密码（以空串提交覆盖）。确认清除？',
        '清除密码',
        { type: 'warning', confirmButtonText: '确认清除', cancelButtonText: '取消' },
      )
    } catch {
      return
    }
  }
  saving.value = true
  try {
    const body = buildBody()
    if (dlg.isEdit) {
      await proxyApi.update(dlg.id, body)
      ElMessage.success('代理已更新')
    } else {
      await proxyApi.create(body)
      ElMessage.success('代理已创建')
    }
    dirty.disarm()
    dlg.visible = false
    dlg.form.password = '' // 敏感字段用完即清
    load()
  } catch (e) {
    ElMessage.error(errMsg(e))
    dlg.form.password = ''
  } finally {
    saving.value = false
  }
}

onMounted(load)
</script>

<style scoped>
/* 说明条走全局 .card-subtle（内层浅底卡），这里只补块间距 */
.proxy-note {
  margin-bottom: var(--nx-space-3);
}
.proxy-note-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--nx-space-1) var(--nx-space-2);
  font-size: var(--nx-font-small);
}
.proxy-note-icon {
  color: var(--nx-accent);
}
.proxy-note-summary {
  color: var(--nx-text-2);
}
.proxy-note-body {
  margin-top: var(--nx-space-2);
  color: var(--nx-text-3);
  font-size: var(--nx-font-small);
  line-height: 1.65;
}
.proxy-panel .mono {
  padding: 1px var(--nx-space-2);
  border-radius: var(--nx-radius-sm);
  background: var(--nx-inset);
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: var(--nx-font-caption);
}
.tip-item {
  font-size: var(--nx-font-caption);
  line-height: 1.6;
  white-space: nowrap;
}
.pwd-block {
  width: 100%;
}
.pwd-block .el-checkbox {
  margin-top: var(--nx-space-1);
}
.tags-editor {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--nx-space-2);
  width: 100%;
}
.tag-input {
  width: 220px;
}
.hint {
  margin-top: var(--nx-space-1);
}

/* 手机：代理卡片（外框走全局 .card-subtle，内层浅底卡不叠阴影） */
.proxy-cards {
  display: flex;
  flex-direction: column;
  gap: var(--nx-space-2);
}
.proxy-card {
  min-width: 0;
}
.proxy-card-head {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
}
.proxy-card-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--nx-text);
  font-weight: 600;
  font-size: var(--nx-font-body);
  text-overflow: ellipsis;
  white-space: nowrap;
}
.proxy-panel .proxy-card-addr {
  margin-top: var(--nx-space-1);
  padding: 0;
  background: none;
  color: var(--nx-text-2);
  word-break: break-all;
}
.proxy-card-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--nx-space-1) var(--nx-space-2);
  margin-top: var(--nx-space-1);
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.proxy-card-noproxy {
  align-items: flex-start;
}
.proxy-card-foot {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--nx-space-2);
  margin-top: var(--nx-space-3);
  padding-top: var(--nx-space-3);
  border-top: 1px solid var(--nx-border-subtle);
}
.proxy-card-foot .spacer {
  flex: 1;
}

@media (max-width: 839px) {
  /* 手机：搜索独占一行，新建与刷新并排，避免三个控件各占一行 */
  .proxy-panel .toolbar .search-input {
    order: -1;
    flex: 1 0 100%;
  }
  .proxy-panel .toolbar > .el-button {
    flex: 1 1 0;
  }
}

@media (min-width: 1100px) {
  .proxy-cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(420px, 1fr));
    align-items: start;
  }
}
.proxy-note-jump {
  margin-top: var(--nx-space-1);
}
</style>
