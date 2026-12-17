<template>
  <el-drawer
    :model-value="visible"
    :title="row ? `模型详情 · ${row.model}` : '模型详情'"
    :size="drawerSize"
    destroy-on-close
    @update:model-value="(v: boolean) => emit('update:visible', v)"
  >
    <template v-if="row">
      <!-- 顶部状态摘要 -->
      <div class="head">
        <CopyText :text="row.model" />
        <el-tag v-if="row.wildcard" size="small" type="warning" effect="plain">通配</el-tag>
        <el-tag v-if="row.autoManaged" size="small" type="primary" effect="plain">自动托管</el-tag>
        <el-tag :type="healthTagType" size="small" effect="plain">{{ healthLabel }}</el-tag>
        <el-tag :type="priceTagType" size="small" effect="plain">{{ priceLabel }}</el-tag>
      </div>

      <!-- 1. 基本信息 -->
      <div class="group-title">基本信息</div>
      <el-descriptions :column="isMobile ? 1 : 2" border size="small">
        <el-descriptions-item label="对外模型名">
          <CopyText :text="row.model" />
        </el-descriptions-item>
        <el-descriptions-item label="路由条数">
          {{ row.enabledCount }} 启用 / {{ row.totalCount }} 总计
        </el-descriptions-item>
        <el-descriptions-item label="最小优先级">
          <span v-if="row.minPriority != null">{{ row.minPriority }}</span>
          <span v-else class="muted">—</span>
        </el-descriptions-item>
        <el-descriptions-item label="别名数">{{ row.aliases.length }}</el-descriptions-item>
        <el-descriptions-item label="最近更新">{{ fmtTime(row.updatedAt) }}</el-descriptions-item>
        <el-descriptions-item label="健康状态">
          <span :class="{ 'text-error': row.health === 'error', 'text-warn': row.health === 'warn' }">
            {{ row.healthText }}
          </span>
        </el-descriptions-item>
      </el-descriptions>

      <!-- 2. 路由上游 -->
      <div class="group-title">
        上游路由
        <el-button
          class="group-action"
          link
          type="primary"
          :icon="Plus"
          @click="emit('add-route', row.model)"
        >
          新增路由
        </el-button>
      </div>
      <el-table :data="row.routes" size="small">
        <el-table-column label="上游" :min-width="isMobile ? 120 : 150" show-overflow-tooltip>
          <template #default="{ row: r }">
            <span class="cell-inline">
              <el-button
                link
                type="primary"
                class="name-link"
                :title="`查看上游配置：${r.upstream_name}`"
                @click="emit('goto-upstream', r.upstream_id)"
              >
                {{ r.upstream_name }}
              </el-button>
              <el-tag
                v-if="healthOf(r) !== 'ok'"
                size="small"
                :type="healthOf(r) === 'error' ? 'danger' : 'warning'"
                effect="plain"
              >
                {{ healthOf(r) === 'error' ? '异常' : '停用' }}
              </el-tag>
            </span>
            <!-- 手机收起上游模型名 / 优先级 / 权重三列，次要信息折到第一列副行 -->
            <div v-if="isMobile" class="sub-line">
              <template v-if="r.override_model">{{ r.override_model }} · </template>
              优先级 {{ r.priority }} · 权重 {{ r.weight }}
            </div>
          </template>
        </el-table-column>
        <el-table-column v-if="!isMobile" label="上游模型名" min-width="150" show-overflow-tooltip>
          <template #default="{ row: r }">
            <span v-if="r.override_model">{{ r.override_model }}</span>
            <span v-else class="muted">与对外模型名相同</span>
          </template>
        </el-table-column>
        <el-table-column v-if="!isMobile" prop="priority" label="优先级" width="80" align="center" />
        <el-table-column v-if="!isMobile" prop="weight" label="权重" width="70" align="center" />
        <el-table-column label="状态" :width="isMobile ? 68 : 86" align="center">
          <template #default="{ row: r }">
            <el-tag effect="plain" :type="r.enabled ? 'success' : 'info'" size="small">
              {{ r.enabled ? '启用' : '禁用' }}
            </el-tag>
          </template>
        </el-table-column>
        <el-table-column label="操作" :width="isMobile ? 60 : 76" align="center">
          <template #default="{ row: r }">
            <el-button link type="primary" @click="emit('edit-route', r)">编辑</el-button>
          </template>
        </el-table-column>
      </el-table>

      <!-- 3. 别名 -->
      <div class="group-title">
        别名
        <el-button
          class="group-action"
          link
          type="primary"
          :icon="Plus"
          @click="emit('add-alias', row.model)"
        >
          新增别名
        </el-button>
        <el-button
          class="group-action"
          link
          type="primary"
          @click="emit('goto-aliases', row.model)"
        >
          查看全部
        </el-button>
      </div>
      <el-table v-if="row.aliases.length" :data="row.aliases" size="small">
        <el-table-column label="别名" :min-width="isMobile ? 130 : 160">
          <template #default="{ row: a }">
            <CopyText :text="a.alias" :truncate="24" />
          </template>
        </el-table-column>
        <el-table-column label="状态" :width="isMobile ? 76 : 90" align="center">
          <template #default="{ row: a }">
            <el-tag effect="plain" :type="a.enabled ? 'success' : 'info'" size="small">
              {{ a.enabled ? '启用' : '停用' }}
            </el-tag>
          </template>
        </el-table-column>
      </el-table>
      <el-alert
        v-else
        type="info"
        :closable="false"
        show-icon
        title="还没有别名。调用方可以直接使用模型名；如果希望更好记，可以添加别名。"
      />

      <!-- 4. 价格 -->
      <div class="group-title">
        价格
        <el-button
          class="group-action"
          link
          type="primary"
          :icon="Coin"
          @click="emit('goto-pricing', row.model)"
        >
          配置价格
        </el-button>
      </div>
      <el-table :data="priceRows" size="small">
        <el-table-column v-if="!isMobile" label="上游" min-width="140" show-overflow-tooltip>
          <template #default="{ row: p }">{{ p.upstreamName }}</template>
        </el-table-column>
        <el-table-column label="上游模型名" :min-width="isMobile ? 118 : 150" show-overflow-tooltip>
          <template #default="{ row: p }">
            <CopyText :text="p.modelId" :truncate="isMobile ? 26 : 22" />
            <div v-if="isMobile" class="sub-line">{{ p.upstreamName }}</div>
          </template>
        </el-table-column>
        <el-table-column label="计价" :width="isMobile ? 80 : 100" align="center">
          <template #default="{ row: p }">
            <el-tag v-if="p.state === 'unknown'" size="small" type="info" effect="plain">
              通配待定
            </el-tag>
            <el-tag v-else :type="p.state ? 'success' : 'warning'" size="small" effect="plain">
              {{ p.state ? '已定价' : '未定价' }}
            </el-tag>
          </template>
        </el-table-column>
        <el-table-column label="操作" :width="isMobile ? 62 : 76" align="center">
          <template #default="{ row: p }">
            <el-button
              link
              type="primary"
              size="small"
              :disabled="p.modelId.includes('*')"
              :title="p.modelId.includes('*') ? '通配路由请先在路由中填写上游模型名' : '打开按模型定价'"
              @click="emit('edit-pricing', p.modelId, p.upstreamId)"
            >
              {{ p.state === true ? '调整' : '定价' }}
            </el-button>
          </template>
        </el-table-column>
      </el-table>
      <div class="hint">未定价模型仍可调用，但成本不会计入统计。</div>

      <!-- 5. 调用示例 -->
      <div class="group-title">调用示例</div>
      <div class="hint">
        将 <span class="mono">&lt;API_KEY&gt;</span> 替换为「密钥」页创建的完整密钥。
      </div>
      <pre class="mono code-block curl-example">{{ curlExample }}</pre>
      <el-button size="small" :icon="CopyDocument" @click="copyCurl">复制示例</el-button>
    </template>
  </el-drawer>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { Coin, CopyDocument, Plus } from '@element-plus/icons-vue'
import CopyText from '@/components/common/CopyText.vue'
import { copyText } from '@/utils/clipboard'
import { fmtTime } from '@/utils/format'
import type { RouteOut, UpstreamOut } from '@/api/types'
import { effectiveModelId, upstreamHealth, type ModelOverviewRow } from '@/composables/useModelOverview'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { gatewayBase } from '@/utils/base'

const props = defineProps<{
  visible: boolean
  row: ModelOverviewRow | null
  upstreams: UpstreamOut[]
}>()

const emit = defineEmits<{
  'update:visible': [boolean]
  'edit-route': [RouteOut]
  'add-route': [string]
  'goto-pricing': [string]
  'goto-aliases': [string]
  'edit-pricing': [string, string]
  'goto-upstream': [string]
  'add-alias': [string]
}>()

const { isMobile } = useBreakpoint()
const drawerSize = computed(() => (isMobile.value ? '100%' : '680px'))

const upstreamMap = computed(() => new Map(props.upstreams.map((u) => [u.id, u])))

function healthOf(r: RouteOut) {
  return upstreamHealth(upstreamMap.value.get(r.upstream_id))
}

const healthLabel = computed(() => {
  if (!props.row) return ''
  return props.row.health === 'ok' ? '正常' : props.row.health === 'warn' ? '部分异常' : '异常'
})
const healthTagType = computed(() => {
  if (!props.row) return 'info'
  return props.row.health === 'ok' ? 'success' : props.row.health === 'warn' ? 'warning' : 'danger'
})

const priceLabel = computed(() => {
  switch (props.row?.priceState) {
    case 'priced':
      return '已定价'
    case 'partial':
      return '部分已定价'
    case 'unpriced':
      return '未定价'
    default:
      return '待定'
  }
})
const priceTagType = computed(() => {
  switch (props.row?.priceState) {
    case 'priced':
      return 'success'
    case 'partial':
      return 'warning'
    case 'unpriced':
      return 'warning'
    default:
      return 'info'
  }
})

/** 价格明细：每条路由一行（实际模型名 + 是否已配价格） */
const priceRows = computed(() => {
  if (!props.row) return []
  return props.row.routes.map((r) => ({
    upstreamId: r.upstream_id,
    upstreamName: r.upstream_name,
    modelId: effectiveModelId(r),
    state: props.row!.priceByRoute[r.id] ?? 'unknown',
  }))
})

/** 网关调用地址：以浏览器当前 origin + 部署前缀为准（反代/子路径场景下即用户访问地址） */
const gatewayBaseUrl = computed(() => gatewayBase())
const curlExample = computed(() => {
  const model = props.row?.model ?? '<MODEL>'
  // 模型名由管理员配置，可能包含单引号/双引号：先 JSON 序列化再按 shell 单引号规则转义
  const payload = JSON.stringify({ model, messages: [{ role: 'user', content: 'hi' }] })
  const shellPayload = `'${payload.replace(/'/g, `'\\''`)}'`
  return [
    `curl ${gatewayBaseUrl.value}/chat/completions \\`,
    `  -H "Authorization: Bearer <API_KEY>" \\`,
    `  -H "Content-Type: application/json" \\`,
    `  -d ${shellPayload}`,
  ].join('\n')
})

function copyCurl() {
  void copyText(curlExample.value, '已复制调用示例')
}
</script>

<style scoped>
.head {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  margin-bottom: 12px;
}
.group-title {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 18px 0 8px;
  font-size: var(--nx-font-body);
  font-weight: 600;
  color: var(--nx-text);
}
.group-action {
  font-weight: 400;
}
.name-link {
  max-width: 100%;
  height: auto;
  padding: 0;
  font-weight: 500;
  justify-content: flex-start;
}
.name-link :deep(span) {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.hint {
  margin-top: var(--nx-space-2);
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.7;
}
.curl-example {
  margin: var(--nx-space-2) 0;
  font-size: var(--nx-font-caption);
  word-break: break-all;
}
.text-error {
  color: var(--nx-danger);
}
.text-warn {
  color: var(--nx-warning-strong);
}
.cell-inline {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
</style>
