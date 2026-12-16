<template>
  <div class="section-body" v-loading="pageLoading">
    <div class="page-head">
      <p class="page-desc">{{ MODEL_TAB_COPY.routes.pageDesc }}</p>
      <div class="page-head-summary">
        <span><b>{{ uniqueModelCount }}</b> 个对外模型</span>
        <span><b>{{ drafts.length }}</b> 条路由</span>
        <span><b>{{ enabledCount }}</b> 条已启用</span>
      </div>
    </div>

    <div class="toolbar routes-toolbar">
      <el-radio-group v-model="viewMode">
        <el-radio-button value="models">模型总览</el-radio-button>
        <el-radio-button value="routes">路由配置</el-radio-button>
      </el-radio-group>
      <ListViewToggle v-model="listView" />

      <template v-if="viewMode === 'models'">
        <el-input
          class="w-260"
          v-model="modelKeyword"
          placeholder="搜索模型名 / 上游 / 别名"
          clearable
          :prefix-icon="Search"
          />
        <el-button :icon="Refresh" @click="refresh">刷新</el-button>
        <div class="spacer" />
        <el-button :icon="Plus" @click="openCreate">新增路由</el-button>
        <div class="hint" v-if="unpricedModelCount > 0">
          {{ unpricedModelCount }} 个模型未定价：仍可调用，但不会计入成本统计
        </div>
        <div v-if="diffTotal > 0" class="hint diff-summary">
          待保存：新增 {{ draftDiff.added }} · 修改 {{ draftDiff.modified }} · 删除 {{ draftDiff.deleted }}
        </div>
        <template v-if="dirtyCount > 0">
          <div class="hint">{{ dirtyCount }} 条改动未保存</div>
          <el-button @click="discardLocal">放弃改动</el-button>
          <el-button type="primary" :loading="saving" @click="saveAll">保存全部</el-button>
        </template>
      </template>

      <template v-else>
        <el-input
          v-model="routeKeyword"
          class="w-200"
          placeholder="搜索模型 / 上游"
          clearable
          :prefix-icon="Search"
        />
        <el-select v-model="routeStatusFilter" class="filter-select" aria-label="路由状态">
          <el-option label="全部状态" value="all" />
          <el-option label="已启用" value="enabled" />
          <el-option label="已停用" value="disabled" />
          <el-option label="未保存改动" value="dirty" />
        </el-select>
        <el-button type="primary" :icon="Plus" @click="openCreate">新增路由</el-button>
        <el-button :icon="Refresh" @click="refresh">刷新</el-button>
        <el-button @click="discardLocal">放弃改动</el-button>
        <div class="spacer" />
        <div class="hint" v-if="dirtyCount > 0">{{ dirtyCount }} 条改动未保存</div>
        <div v-if="diffTotal > 0" class="hint diff-summary">
          新增 {{ draftDiff.added }} · 修改 {{ draftDiff.modified }} · 删除 {{ draftDiff.deleted }}
        </div>
        <el-button type="primary" :loading="saving" @click="saveAll">
          保存全部改动（{{ drafts.length }} 条）
        </el-button>
      </template>
    </div>

    <el-alert
      v-if="viewMode === 'routes'"
      type="info"
      :closable="false"
      show-icon
      style="margin-bottom: 16px"
    >
      <template #title>请求如何分配到上游</template>
      <div class="hint">
        <div>· 模型名支持 <span class="mono">*</span> 通配；一个模型可以绑定多个上游。</div>
        <div>· 优先级数字越小越先使用，同一优先级内按权重分配流量。</div>
        <div>· 修改先暂存在本地，点「保存全部」后才会覆盖线上路由。</div>
        <div>· 重试、熔断和「锁定上游」在编辑路由时设置；锁定后失败不再重试，也不会切换上游。</div>
      </div>
    </el-alert>

    <!-- 加载失败：不展示空表格，给出重试入口 -->
    <el-card v-if="listError" class="section-card">
      <ErrorState title="模型路由加载失败" :message="listError" @retry="loadData" />
    </el-card>

    <!-- ===== 模型视图：按对外模型名聚合 ===== -->
    <el-card v-if="!listError && viewMode === 'models'" shadow="never" class="section-card">
      <!-- 手机：模型卡片，聚合上游、价格与健康度 -->
      <div v-if="showCards" v-loading="pageLoading" class="route-cards">
        <EmptyState v-if="!filteredOverviewRows.length" :title="modelsEmptyTitle" :description="modelsEmptyText">
          <template #actions>
            <el-button type="primary" :icon="Plus" @click="openCreate">新增路由</el-button>
          </template>
        </EmptyState>
        <article v-for="row in pagedOverviewRows" :key="row.model" class="route-card">
          <div class="route-card-head">
            <CopyText :text="row.model" :truncate="26" />
            <el-tag v-if="row.wildcard" size="small" type="warning" effect="plain">通配</el-tag>
            <el-tag v-if="row.autoManaged" size="small" type="primary" effect="plain">自动</el-tag>
          </div>
          <div v-if="row.upstreamNames.length" class="route-card-meta">
            {{ row.upstreamNames.join('、') }}
          </div>
          <div class="route-card-tags">
            <el-tag :type="priceTagType(row.priceState)" size="small" effect="plain" :title="priceTooltip(row)">
              {{ priceLabel(row.priceState) }}
            </el-tag>
            <el-tag :type="healthTagType(row.health)" size="small" effect="plain" :title="row.healthText">
              {{ healthLabel(row.health) }}
            </el-tag>
            <span class="route-card-count" :class="{ 'text-warn': row.enabledCount === 0 }">
              路由 {{ row.enabledCount }}/{{ row.totalCount }}
            </span>
            <span v-if="row.aliases.length" class="route-card-count">别名 {{ row.aliases.length }}</span>
          </div>
          <div class="route-card-foot">
            <span class="spacer" />
            <el-button size="small" @click="openDetail(row)">查看详情</el-button>
          </div>
        </article>
      </div>

      <el-table v-else :data="pagedOverviewRows" v-loading="pageLoading" size="small">
        <template #empty>
          <EmptyState :title="modelsEmptyTitle" :description="modelsEmptyText">
            <template #actions>
              <el-button type="primary" :icon="Plus" @click="openCreate">新增路由</el-button>
            </template>
          </EmptyState>
        </template>

        <el-table-column label="对外模型名" :min-width="isNarrow ? 110 : isCompact ? 180 : isTablet ? 200 : isDense ? 215 : 230" :show-overflow-tooltip="!isNarrow">
          <template #default="{ row }">
            <div class="cell-inline">
              <CopyText :text="row.model" :truncate="28" />
              <el-tag v-if="row.wildcard" size="small" type="warning" effect="plain">通配</el-tag>
              <el-tag v-if="row.autoManaged" size="small" type="primary" effect="plain">自动</el-tag>
            </div>
            <div v-if="isNarrow || isTablet" class="sub-line muted">
              <span v-if="row.upstreamNames.length">{{ row.upstreamNames.join('、') }}</span>
              <span v-if="isNarrow" class="route-count">路由 {{ row.enabledCount }}/{{ row.totalCount }}</span>
            </div>
          </template>
        </el-table-column>

        <el-table-column v-if="!isNarrow && !isTablet" label="上游" :min-width="isDense ? 195 : 210">
          <template #default="{ row }">
            <div class="tag-group">
              <el-tag
                v-for="n in row.upstreamNames.slice(0, 2)"
                :key="n"
                size="small"
                effect="plain"
              >
                {{ n }}
              </el-tag>
              <el-tooltip
                v-if="row.upstreamNames.length > 2"
                :content="row.upstreamNames.join('、')"
                placement="top"
              >
                <el-tag size="small" type="info" effect="plain">
                  +{{ row.upstreamNames.length - 2 }}
                </el-tag>
              </el-tooltip>
            </div>
          </template>
        </el-table-column>

        <el-table-column v-if="!isNarrow && !isTablet && !isDense" label="优先级" width="90" align="center">
          <template #default="{ row }">
            <span v-if="row.minPriority != null">{{ row.minPriority }}</span>
            <span v-else class="muted">—</span>
          </template>
        </el-table-column>

        <el-table-column v-if="!isNarrow" label="路由" width="96" align="center">
          <template #default="{ row }">
            <span :class="{ 'text-warn': row.enabledCount === 0 }">
              {{ row.enabledCount }}/{{ row.totalCount }}
            </span>
          </template>
        </el-table-column>

        <el-table-column v-if="!isCompact" label="价格" width="118" align="right">
          <template #default="{ row }">
            <el-tooltip :content="priceTooltip(row)" placement="top">
              <el-tag :type="priceTagType(row.priceState)" size="small" effect="plain">
                {{ priceLabel(row.priceState) }}
              </el-tag>
            </el-tooltip>
          </template>
        </el-table-column>

        <el-table-column v-if="!isNarrow && !isTablet && !isDense" label="别名" width="80" align="center">
          <template #default="{ row }">
            <span v-if="row.aliases.length">{{ row.aliases.length }}</span>
            <span v-else class="muted">—</span>
          </template>
        </el-table-column>

        <el-table-column label="状态" :width="isNarrow ? 76 : isTablet ? 110 : 120" align="center">
          <template #default="{ row }">
            <el-tooltip :content="row.healthText" placement="top">
              <el-tag :type="healthTagType(row.health)" size="small" effect="plain">
                {{ healthLabel(row.health) }}
              </el-tag>
            </el-tooltip>
          </template>
        </el-table-column>

        <el-table-column
          label="操作"
          :width="isNarrow ? 56 : 90"
          :fixed="isNarrow ? false : 'right'"
          align="center"
        >
          <template #default="{ row }">
            <el-button
              link
              type="primary"
              :aria-label="`查看模型 ${row.model} 详情`"
              @click="openDetail(row)"
            >
              详情
            </el-button>
          </template>
        </el-table-column>
      </el-table>
      <TablePager
        v-if="filteredOverviewRows.length"
        v-model:page="modelsPage"
        v-model:size="modelsPageSize"
        :total="filteredOverviewRows.length"
        :page-sizes="[10, 20, 50]"
      />
    </el-card>

    <!-- ===== 路由视图：现有编辑表格 ===== -->
    <el-card v-else-if="!listError" shadow="never" class="section-card">
      <!-- 手机：路由草稿卡片，保留启用、编辑与删除 -->
      <div v-if="showCards" v-loading="pageLoading" class="route-cards">
        <EmptyState v-if="!filteredRoutes.length" :title="routesEmptyTitle" :description="routesEmptyDesc">
          <template #actions>
            <el-button v-if="hasRouteFilter" @click="clearRouteFilters">清空筛选</el-button>
            <el-button type="primary" :icon="Plus" @click="openCreate">新增路由</el-button>
          </template>
        </EmptyState>
        <article v-for="row in pagedRoutes" :key="rowKey(row)" class="route-card">
          <div class="route-card-head">
            <CopyText :text="row.model_pattern" :truncate="24" />
            <el-tag v-if="row.managed_by === 'auto'" size="small" type="primary" effect="plain">自动</el-tag>
            <el-tag v-if="isRowDirty(row)" size="small" type="warning" effect="plain">未保存</el-tag>
            <span class="spacer" />
            <el-switch
              v-model="row.enabled"
              size="small"
              :aria-label="`${row.enabled ? '禁用' : '启用'}路由 ${row.model_pattern}`"
            />
          </div>
          <div class="route-card-meta">{{ row.upstreamName }}</div>
          <div class="route-card-meta">
            优先级 {{ row.priority }} · 权重 {{ row.weight }} · 重试 {{ row.retries }}
            <template v-if="row.override_model"> · 覆盖 {{ row.override_model }}</template>
          </div>
          <div class="route-card-foot">
            <span class="spacer" />
            <el-button size="small" @click="openEditRoute(row)">编辑</el-button>
            <el-button size="small" type="danger" @click="removeRouteRow(row)">删除</el-button>
          </div>
        </article>
      </div>

      <el-table v-else :data="pagedRoutes" size="small">
        <template #empty>
          <EmptyState :title="routesEmptyTitle" :description="routesEmptyDesc">
            <template #actions>
              <el-button v-if="hasRouteFilter" @click="clearRouteFilters">清空筛选</el-button>
              <el-button type="primary" :icon="Plus" @click="openCreate">新增路由</el-button>
            </template>
          </EmptyState>
        </template>

        <el-table-column
          label="模型模式"
          :min-width="isNarrow ? 130 : isTablet ? 220 : 230"
          :show-overflow-tooltip="!isNarrow"
        >
          <template #default="{ row }">
            <div class="cell-inline">
              <CopyText :text="row.model_pattern" :truncate="24" />
              <el-tooltip
                v-if="row.managed_by === 'auto'"
                content="由上游模型同步托管：自动跟随上游模型列表增删。要手动编辑，先关闭该上游的自动跟随"
                placement="top"
              >
                <el-tag size="small" type="primary" effect="plain">自动</el-tag>
              </el-tooltip>
              <el-tag v-if="isRowDirty(row)" size="small" type="warning" effect="plain">未保存</el-tag>
            </div>
            <div v-if="isNarrow || isTablet" class="sub-line muted">
              {{ row.upstreamName }}
            </div>
            <div v-if="isNarrow" class="sub-line muted">
              优先级 {{ row.priority }} · 权重 {{ row.weight }} · 重试 {{ row.retries }}
            </div>
          </template>
        </el-table-column>

        <el-table-column v-if="!isNarrow && !isTablet" label="上游" min-width="180" show-overflow-tooltip>
          <template #default="{ row }">
            <CopyText :text="row.upstreamName" :truncate="24" />
          </template>
        </el-table-column>

        <el-table-column v-if="!isNarrow && !isTablet" label="上游模型名" min-width="140" show-overflow-tooltip>
          <template #default="{ row }">
            <span v-if="row.override_model">{{ row.override_model }}</span>
            <span v-else class="muted">—</span>
          </template>
        </el-table-column>

        <el-table-column v-if="!isNarrow && !isCompact" prop="priority" label="优先级" width="90" align="center" />
        <el-table-column v-if="!isNarrow && !isCompact" prop="weight" label="权重" width="80" align="center" />

        <el-table-column v-if="!isTablet" label="更新时间" width="180">
          <template #default="{ row }">{{ fmtTime(row.updatedAt) }}</template>
        </el-table-column>

        <el-table-column label="启用" :width="isNarrow ? 64 : 80" align="center">
          <template #default="{ row }">
            <el-switch
              v-model="row.enabled"
              size="small"
              :aria-label="`${row.enabled ? '禁用' : '启用'}路由 ${row.model_pattern}`"
            />
          </template>
        </el-table-column>

        <!-- 操作列：窄屏不再 fixed 并把两个按钮收进下拉菜单 -->
        <el-table-column
          label="操作"
          :width="isNarrow ? 80 : 120"
          :fixed="isNarrow ? false : 'right'"
        >
          <template #default="{ row }">
            <el-dropdown
              v-if="isNarrow"
              trigger="click"
              @command="(c: string) => onRowAction(c, row)"
            >
              <el-button size="small" :aria-label="`路由操作 ${row.model_pattern}`">
                操作<el-icon class="el-icon--right"><ArrowDown /></el-icon>
              </el-button>
              <template #dropdown>
                <el-dropdown-menu>
                  <el-dropdown-item command="edit">编辑</el-dropdown-item>
                  <el-dropdown-item command="delete" divided>删除</el-dropdown-item>
                </el-dropdown-menu>
              </template>
            </el-dropdown>
            <template v-else>
              <el-button size="small" link type="primary" @click="openEditRoute(row)">编辑</el-button>
              <el-button size="small" link type="danger" @click="removeRouteRow(row)">删除</el-button>
            </template>
          </template>
        </el-table-column>
      </el-table>
      <TablePager
        v-if="filteredRoutes.length"
        v-model:page="routesPage"
        v-model:size="routesPageSize"
        :total="filteredRoutes.length"
        :page-sizes="[10, 20, 50]"
      />
      <div class="hint table-note">
        重试、熔断、锁定上游与排序在「编辑」弹窗中设置；列表只显示常用参数。
      </div>
    </el-card>

    <!-- 新增 / 编辑弹窗 -->
    <el-dialog
      v-model="dialogVisible"
      :title="dialogTitle"
      class="dlg"
      :close-on-click-modal="false"
      destroy-on-close
      :before-close="(done: () => void) => dirtyGuard.confirmClose(done)"
    >
      <el-form ref="formRef" :model="form" :rules="rules" label-width="120px" @submit.prevent>
        <el-divider content-position="left">基础</el-divider>

        <el-form-item label="模型名 / 通配" prop="model_pattern">
          <el-input
            v-model="form.model_pattern"
            placeholder="支持 * 通配，例如 gpt-4*"
            clearable
          />
          <div class="hint w-full">可填写完整模型名，也可用 * 匹配一组模型。</div>
        </el-form-item>

        <el-form-item label="上游" prop="upstream_id">
          <el-select
            class="w-full"
            v-model="form.upstream_id"
            filterable
            placeholder="请选择上游"
          >
            <el-option v-for="u in upstreams" :key="u.id" :value="u.id" :label="u.name" />
          </el-select>
        </el-form-item>

        <el-form-item label="上游模型名" prop="override_model">
          <el-input
            v-model="form.override_model"
            placeholder="留空则使用请求中的模型名"
            clearable
          />
          <div class="hint w-full">需要把对外模型名映射为上游真实模型名时填写。</div>
        </el-form-item>

        <el-divider content-position="left">路由参数</el-divider>

        <el-form-item label="优先级" prop="priority">
          <el-input-number class="w-200" v-model="form.priority" :min="0" :step="1" :precision="0" />
          <div class="hint w-full">数字越小越先使用；同一优先级内按权重分配流量。</div>
        </el-form-item>

        <el-form-item label="权重" prop="weight">
          <el-input-number class="w-200" v-model="form.weight" :min="1" :step="1" :precision="0" />
          <div class="hint w-full">仅在同一优先级内生效；数值越大，分到的请求越多。</div>
        </el-form-item>

        <el-form-item label="启用" prop="enabled">
          <el-switch v-model="form.enabled" />
        </el-form-item>

        <el-form-item label="排序" prop="sort_order">
          <el-input-number class="w-200" v-model="form.sort_order" :min="0" :step="1" :precision="0" />
          <div class="hint w-full">用于同一优先级内的排序和故障转移顺序；不改变优先级。</div>
        </el-form-item>

        <el-divider content-position="left">重试 / 熔断</el-divider>

        <el-form-item label="重试次数" prop="retries">
          <el-input-number class="w-200" v-model="form.retries" :min="0" :step="1" :precision="0" />
          <div class="hint w-full">请求失败后最多重试几次。</div>
        </el-form-item>

        <el-form-item label="重试状态码" prop="retry_status_codes">
          <el-input
            v-model="form.retry_status_codes"
            placeholder="逗号分隔，留空使用默认值"
            clearable
            @blur="warnIgnoredStatusCodes"
          />
          <div class="hint w-full">触发重试的 HTTP 状态码；留空时使用默认值 429、500、502、503、504。</div>
        </el-form-item>

        <el-form-item label="锁定上游" prop="lock_upstream">
          <el-switch v-model="form.lock_upstream" />
          <div class="hint w-full">开启后，失败时不再重试，也不会切换到其他上游。</div>
        </el-form-item>
      </el-form>

      <template #footer>
        <el-button @click="onCancelDialog">取消</el-button>
        <el-button type="primary" :loading="saving" @click="submitDialog">保存</el-button>
      </template>
    </el-dialog>

    <!-- 模型详情抽屉（模型视图） -->
    <ModelDetailDrawer
      v-model:visible="detailVisible"
      :row="detailRow"
      :upstreams="upstreams"
      @edit-route="onEditRoute"
      @add-route="onAddRoute"
      @goto-pricing="gotoPricing"
      @goto-aliases="gotoAliases"
    />
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRouter } from 'vue-router'
import { ElMessage, ElMessageBox, type FormInstance, type FormRules } from 'element-plus'
import { Plus, ArrowDown, Refresh, Search } from '@element-plus/icons-vue'
import { aliasApi, pricingApi, routeApi, upstreamApi } from '@/api'
import { errMsg } from '@/api/http'
import CopyText from '@/components/common/CopyText.vue'
import ModelDetailDrawer from '@/components/models/ModelDetailDrawer.vue'
import ErrorState from '@/components/common/ErrorState.vue'
import EmptyState from '@/components/common/EmptyState.vue'
import ListViewToggle from '@/components/common/ListViewToggle.vue'
import TablePager from '@/components/common/TablePager.vue'
import { useDirtyGuard } from '@/composables/useDirtyGuard'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { useListView } from '@/composables/useListView'
import { useModelBadges } from '@/composables/useModelBadges'
import { MODEL_TAB_COPY } from './modelCopy'
import { confirmDanger } from '@/utils/confirm'
import { fmtTime } from '@/utils/format'
import {
  buildModelOverview,
  type ModelHealth,
  type ModelOverviewRow,
  type ModelPriceState,
} from '@/composables/useModelOverview'
import type { ModelAliasRow, RouteItem, RouteOut, RuleItem, UpstreamOut } from '@/api/types'

/** 默认重试状态码（可空=默认此列表） */
const DEFAULT_RETRY_CODES = [429, 500, 502, 503, 504]

/** 本地草稿行：可编辑字段取自 RouteItem；展示字段（上游名、时间、id）随行维护 */
interface RouteRow extends RouteItem {
  id: string | null
  upstreamName: string
  createdAt: string | null
  updatedAt: string | null
}

// —— 状态 ——
const pageLoading = ref(false)
const saving = ref(false)
/** 路由列表加载失败信息（非空时展示失败态 + 重试，而不是空表格） */
const listError = ref('')
const upstreams = ref<UpstreamOut[]>([])
/** 价格规则（模型视图判定「是否已计价」） */
const prices = ref<RuleItem[]>([])
/** 模型别名（模型视图展示别名关系） */
const aliases = ref<ModelAliasRow[]>([])
/** 最近一次后端提交结果（用于 diff / 放弃本地修改） */
const serverCommit = ref<RouteOut[]>([])
/** 本地草稿（可编辑工作副本） */
const drafts = ref<RouteRow[]>([])

/** 窄屏/平板：隐藏次要列；≤900 再隐藏价格列，保证 801–1280 不横向滚动 */
const { isMobile: isNarrow, isCompact, isTablet, isDense } = useBreakpoint()
const { viewMode: listView, isCard: showCards } = useListView('routes')

/** 草稿行在本地副本中的下标（分页/筛选后的编辑与删除仍作用于原列表） */
function routeIndexOf(row: RouteRow): number {
  return drafts.value.indexOf(row)
}

function rowKey(row: RouteRow): string {
  return row.id ?? `draft-${routeIndexOf(row)}`
}

function openEditRoute(row: RouteRow) {
  const index = routeIndexOf(row)
  if (index >= 0) openEdit(index)
}

function removeRouteRow(row: RouteRow) {
  const index = routeIndexOf(row)
  if (index >= 0) void removeRow(index)
}

/** 窄屏操作列下拉菜单分发（桌面端仍是行内按钮） */
function onRowAction(command: string, row: RouteRow) {
  const index = routeIndexOf(row)
  if (index < 0) return
  if (command === 'edit') openEdit(index)
  else if (command === 'delete') removeRow(index)
}

// —— 模型视图状态 ——
const router = useRouter()
const viewMode = ref<'models' | 'routes'>('models')
const modelKeyword = ref('')
const detailVisible = ref(false)
const detailRow = ref<ModelOverviewRow | null>(null)

const enabledCount = computed(() => drafts.value.filter((r) => r.enabled).length)
const uniqueModelCount = computed(() => new Set(drafts.value.map((r) => r.model_pattern)).size)

/** 草稿 → 聚合视图输入（未保存草稿用合成 id，保证逐行价格判定键稳定） */
function overviewRoutes(): RouteOut[] {
  return drafts.value.map((r, i) => ({
    id: r.id ?? `draft-${i}`,
    model_pattern: r.model_pattern,
    upstream_id: r.upstream_id,
    upstream_name: r.upstreamName,
    override_model: r.override_model ?? null,
    priority: r.priority ?? 10,
    weight: r.weight ?? 1,
    enabled: r.enabled ?? true,
    retries: r.retries ?? 2,
    retry_status_codes: r.retry_status_codes ?? [...DEFAULT_RETRY_CODES],
    lock_upstream: r.lock_upstream ?? false,
    sort_order: r.sort_order ?? 0,
    managed_by: r.managed_by ?? null,
    created_at: r.createdAt ?? '',
    updated_at: r.updatedAt ?? '',
  }))
}

/** 模型视图行（基于本地草稿实时聚合，未保存改动也能看到） */
const overviewRows = computed(() =>
  buildModelOverview(overviewRoutes(), upstreams.value, prices.value, aliases.value),
)

const filteredOverviewRows = computed(() => {
  const kw = modelKeyword.value.trim().toLowerCase()
  if (!kw) return overviewRows.value
  return overviewRows.value.filter(
    (r) =>
      r.model.toLowerCase().includes(kw) ||
      r.upstreamNames.some((n) => n.toLowerCase().includes(kw)) ||
      r.aliases.some((a) => a.alias.toLowerCase().includes(kw)),
  )
})

/** 模型视图分页 */
const modelsPage = ref(1)
const modelsPageSize = ref(20)
const pagedOverviewRows = computed(() => {
  const maxPage = Math.max(1, Math.ceil(filteredOverviewRows.value.length / modelsPageSize.value))
  const current = Math.min(Math.max(modelsPage.value, 1), maxPage)
  const start = (current - 1) * modelsPageSize.value
  return filteredOverviewRows.value.slice(start, start + modelsPageSize.value)
})
watch([modelKeyword, modelsPageSize], () => {
  modelsPage.value = 1
})
watch(
  () => filteredOverviewRows.value.length,
  (n) => {
    const maxPage = Math.max(1, Math.ceil(n / modelsPageSize.value))
    if (modelsPage.value > maxPage) modelsPage.value = maxPage
  },
)

// —— 路由配置视图筛选 / 分页 ——
type RouteStatusFilter = 'all' | 'enabled' | 'disabled' | 'dirty'
const routeKeyword = ref('')
const routeStatusFilter = ref<RouteStatusFilter>('all')
const hasRouteFilter = computed(
  () => routeKeyword.value.trim() !== '' || routeStatusFilter.value !== 'all',
)
const filteredRoutes = computed(() => {
  const kw = routeKeyword.value.trim().toLowerCase()
  return drafts.value.filter((row) => {
    if (kw) {
      const hay = [row.model_pattern, row.upstreamName, row.override_model ?? '']
        .join(' ')
        .toLowerCase()
      if (!hay.includes(kw)) return false
    }
    if (routeStatusFilter.value === 'enabled') return !!row.enabled
    if (routeStatusFilter.value === 'disabled') return !row.enabled
    if (routeStatusFilter.value === 'dirty') return isRowDirty(row)
    return true
  })
})
const routesPage = ref(1)
const routesPageSize = ref(20)
const pagedRoutes = computed(() => {
  const maxPage = Math.max(1, Math.ceil(filteredRoutes.value.length / routesPageSize.value))
  const current = Math.min(Math.max(routesPage.value, 1), maxPage)
  const start = (current - 1) * routesPageSize.value
  return filteredRoutes.value.slice(start, start + routesPageSize.value)
})
watch([routeKeyword, routeStatusFilter, routesPageSize], () => {
  routesPage.value = 1
})
watch(
  () => filteredRoutes.value.length,
  (n) => {
    const maxPage = Math.max(1, Math.ceil(n / routesPageSize.value))
    if (routesPage.value > maxPage) routesPage.value = maxPage
  },
)
const routesEmptyTitle = computed(() => {
  if (hasRouteFilter.value) return '没有匹配的路由'
  return '还没有路由'
})
const routesEmptyDesc = computed(() =>
  hasRouteFilter.value ? '调整关键词或状态筛选后再试。' : '点击「新增路由」创建第一条路由。',
)
function clearRouteFilters() {
  routeKeyword.value = ''
  routeStatusFilter.value = 'all'
}

const modelsEmptyTitle = computed(() =>
  modelKeyword.value.trim() ? '没有匹配的模型' : '还没有模型',
)
const modelsEmptyText = computed(() =>
  modelKeyword.value.trim()
    ? '换个关键词，或清空搜索后再试。'
    : '新增一条路由，把对外模型名绑定到上游。',
)

/** 未配 / 部分配价格的模型数（用于工具栏提示） */
const unpricedModelCount = computed(
  () =>
    overviewRows.value.filter((r) => r.priceState === 'unpriced' || r.priceState === 'partial')
      .length,
)

function priceLabel(s: ModelPriceState): string {
  switch (s) {
    case 'priced':
      return '已定价'
    case 'partial':
      return '部分定价'
    case 'unpriced':
      return '未定价'
    default:
      return '待定'
  }
}

function priceTagType(s: ModelPriceState): 'success' | 'warning' | 'info' {
  if (s === 'priced') return 'success'
  if (s === 'unknown') return 'info'
  return 'warning'
}

function priceTooltip(row: ModelOverviewRow): string {
  if (row.priceState === 'unknown') {
    return '通配路由未指定上游模型名，无法判断实际使用哪个模型；请补全上游模型名，或直接为实际模型定价。'
  }
  if (row.priceState === 'priced') return '该模型下所有路由均已配置价格'
  return `已为 ${row.pricedRouteCount}/${row.determinateRouteCount} 条路由配置价格；未配置的路由仍可调用，但不计入成本。`
}

function healthLabel(h: ModelHealth): string {
  return h === 'ok' ? '正常' : h === 'warn' ? '部分异常' : '异常'
}

function healthTagType(h: ModelHealth): 'success' | 'warning' | 'danger' {
  return h === 'ok' ? 'success' : h === 'warn' ? 'warning' : 'danger'
}

/** 打开模型详情抽屉 */
function openDetail(row: ModelOverviewRow) {
  detailRow.value = row
  detailVisible.value = true
}

/** 详情内编辑某条路由：切回路由视图并打开该行编辑弹窗 */
function onEditRoute(route: RouteOut) {
  const idx = drafts.value.findIndex((r, i) => (r.id ?? `draft-${i}`) === route.id)
  if (idx < 0) return
  viewMode.value = 'routes'
  detailVisible.value = false
  openEdit(idx)
}

/** 详情内为该模型新增路由：切回路由视图并预填模型名 */
function onAddRoute(model: string) {
  viewMode.value = 'routes'
  detailVisible.value = false
  // 预填必须在 snapshot 之前完成，否则刚打开就被判为「有未保存修改」
  openCreate({ model_pattern: model })
}

function gotoPricing(model: string) {
  router.push({ name: 'models', query: { tab: 'pricing', model } })
}

function gotoAliases(model: string) {
  router.push({ name: 'models', query: { tab: 'aliases', model } })
}

// —— 弹窗状态 ——
const dialogVisible = ref(false)
const dialogIndex = ref(-1)
const isEdit = ref(false)

interface FormState {
  model_pattern: string
  upstream_id: string
  override_model: string
  priority: number
  weight: number
  enabled: boolean
  retries: number
  retry_status_codes: string
  lock_upstream: boolean
  sort_order: number
}

function defaultForm(): FormState {
  return {
    model_pattern: '',
    upstream_id: '',
    override_model: '',
    priority: 10,
    weight: 1,
    enabled: true,
    retries: 2,
    retry_status_codes: '',
    lock_upstream: false,
    sort_order: 0,
  }
}

const form = reactive<FormState>(defaultForm())
const formRef = ref<FormInstance>()

const rules: FormRules = {
  model_pattern: [{ required: true, message: '请输入模型名或通配模式', trigger: 'blur' }],
  upstream_id: [{ required: true, message: '请选择上游', trigger: 'change' }],
  weight: [
    {
      validator: (_r, v: number, cb) => {
        if (v == null || !(v >= 1)) cb(new Error('权重需 ≥ 1'))
        else cb()
      },
      trigger: 'change',
    },
  ],
}

const dialogTitle = computed(() => (isEdit.value ? '编辑路由' : '新增路由'))

/** 脏表单守卫：弹窗内有未保存修改时关闭前二次确认 */
const dirtyGuard = useDirtyGuard(() => form)

const dirtyCount = computed(() => drafts.value.filter((r) => isRowDirty(r)).length)
const { routeDirty } = useModelBadges()

/** 未保存的路由草稿：离开页面 / 关闭标签前二次确认，避免静默丢失 */
async function confirmLeaveDrafts(): Promise<boolean> {
  if (dirtyCount.value === 0) return true
  try {
    await ElMessageBox.confirm(
      `有 ${dirtyCount.value} 条路由改动尚未保存，离开后将丢失。`,
      '未保存的路由改动',
      {
        type: 'warning',
        confirmButtonText: '丢弃并离开',
        cancelButtonText: '继续编辑',
      },
    )
    return true
  } catch {
    return false
  }
}

function onBeforeUnload(e: BeforeUnloadEvent) {
  if (dirtyCount.value === 0) return
  e.preventDefault()
  e.returnValue = ''
}

onBeforeRouteLeave(() => confirmLeaveDrafts())

watch(
  dirtyCount,
  (n) => {
    routeDirty.value = n
    if (n > 0) window.addEventListener('beforeunload', onBeforeUnload)
    else window.removeEventListener('beforeunload', onBeforeUnload)
  },
  { immediate: true },
)
onBeforeUnmount(() => {
  window.removeEventListener('beforeunload', onBeforeUnload)
  routeDirty.value = 0
})
/** 常驻差异摘要：新增 / 修改 / 删除；删除全部路由时也能提前看到影响 */
const draftDiff = computed(() => computeDiff())
const diffTotal = computed(
  () => draftDiff.value.added + draftDiff.value.modified + draftDiff.value.deleted,
)

// —— 数据加载 ——
async function loadData() {
  pageLoading.value = true
  try {
    const [routesRes, upstreamsRes, pricesRes, aliasesRes] = await Promise.allSettled([
      routeApi.list(),
      upstreamApi.list(),
      pricingApi.list(),
      aliasApi.list(),
    ])
    if (routesRes.status === 'fulfilled') {
      const routes = routesRes.value
      serverCommit.value = routes
      listError.value = ''
      drafts.value = routes.map((r) => ({
        id: r.id,
        model_pattern: r.model_pattern,
        upstream_id: r.upstream_id,
        override_model: r.override_model,
        priority: r.priority,
        weight: r.weight,
        enabled: r.enabled,
        retries: r.retries,
        retry_status_codes: [...(r.retry_status_codes ?? [])],
        lock_upstream: r.lock_upstream,
        sort_order: r.sort_order,
        managed_by: r.managed_by,
        upstreamName: r.upstream_name,
        createdAt: r.created_at,
        updatedAt: r.updated_at,
      }))
    } else {
      listError.value = errMsg(routesRes.reason)
      ElMessage.error(errMsg(routesRes.reason))
    }
    if (upstreamsRes.status === 'fulfilled') upstreams.value = upstreamsRes.value
    else ElMessage.error(errMsg(upstreamsRes.reason))
    if (pricesRes.status === 'fulfilled') prices.value = pricesRes.value
    else ElMessage.error(errMsg(pricesRes.reason))
    if (aliasesRes.status === 'fulfilled') aliases.value = aliasesRes.value
    else ElMessage.error(errMsg(aliasesRes.reason))
  } finally {
    pageLoading.value = false
  }
}

onMounted(loadData)

// —— 弹窗打开 / 回填 ——
/** 打开新增弹窗；prefill 用于预填（如从模型详情带入模型名），预填后再记脏检查基线 */
function openCreate(prefill?: Partial<FormState>) {
  isEdit.value = false
  dialogIndex.value = -1
  Object.assign(form, defaultForm(), prefill ?? {})
  dirtyGuard.snapshot()
  dialogVisible.value = true
}

function openEdit(index: number) {
  const row = drafts.value[index]
  if (!row) return
  isEdit.value = true
  dialogIndex.value = index
  Object.assign(form, {
    model_pattern: row.model_pattern,
    upstream_id: row.upstream_id,
    override_model: row.override_model ?? '',
    priority: row.priority ?? 10,
    weight: row.weight ?? 1,
    enabled: row.enabled ?? true,
    retries: row.retries ?? 2,
    retry_status_codes: codesToText(row.retry_status_codes),
    lock_upstream: row.lock_upstream ?? false,
    sort_order: row.sort_order ?? 0,
  })
  dirtyGuard.snapshot()
  dialogVisible.value = true
}

function codesToText(codes?: number[] | null): string {
  return (codes ?? []).join(',')
}

function parseCodes(text: string): number[] {
  const parts = text
    .split(/[,，\s]+/)
    .map((s) => s.trim())
    .filter((s) => s.length > 0)
  if (!parts.length) return [...DEFAULT_RETRY_CODES]
  return parts.map((s) => Number(s)).filter((n) => !Number.isNaN(n))
}

/** 提取输入中会被 parseCodes 静默丢弃的非数字项（用于失焦即时提示，不阻断合法项） */
function ignoredStatusCodes(text: string): string[] {
  const parts = text
    .split(/[,，\s]+/)
    .map((s) => s.trim())
    .filter((s) => s.length > 0)
  if (!parts.length) return []
  return parts.filter((s) => Number.isNaN(Number(s)))
}

/** 输入框失焦时：把被丢弃的非法状态码项提示出来 */
function warnIgnoredStatusCodes() {
  const bad = ignoredStatusCodes(form.retry_status_codes)
  if (bad.length) {
    ElMessage.warning(`已忽略非法状态码：${bad.join('、')}`)
  }
}

function upstreamNameOf(id: string): string {
  const u = upstreams.value.find((x) => x.id === id)
  if (u) return u.name
  const c = serverCommit.value.find((x) => x.upstream_id === id)
  return c ? c.upstream_name : id
}

function formToFields(f: FormState): RouteItem {
  return {
    model_pattern: f.model_pattern.trim(),
    upstream_id: f.upstream_id,
    override_model: f.override_model.trim() || null,
    priority: f.priority,
    weight: f.weight,
    enabled: f.enabled,
    retries: f.retries,
    retry_status_codes: parseCodes(f.retry_status_codes),
    lock_upstream: f.lock_upstream,
    sort_order: f.sort_order,
  }
}

async function submitDialog() {
  if (!formRef.value || saving.value) return
  try {
    await formRef.value.validate()
  } catch {
    return
  }
  const fields = formToFields(form)
  if (isEdit.value && dialogIndex.value >= 0) {
    const prev = drafts.value[dialogIndex.value]
    drafts.value[dialogIndex.value] = {
      ...fields,
      id: prev?.id ?? null,
      upstreamName: upstreamNameOf(fields.upstream_id),
      createdAt: prev?.createdAt ?? null,
      updatedAt: prev?.updatedAt ?? null,
    }
  } else {
    drafts.value.push({
      ...fields,
      id: null,
      upstreamName: upstreamNameOf(fields.upstream_id),
      createdAt: null,
      updatedAt: null,
    })
  }
  dirtyGuard.disarm()
  dialogVisible.value = false
  ElMessage.info('已加入草稿，点「保存全部」后生效')
}

/** 弹窗取消按钮：脏表单先二次确认再关闭 */
function onCancelDialog() {
  dirtyGuard.confirmThen(() => {
    dialogVisible.value = false
  })
}

// —— 删除 ——
async function removeRow(index: number) {
  const row = drafts.value[index]
  if (!row) return
  const ok = await confirmDanger({
    title: '删除路由',
    message: `将从草稿移除路由「${row.model_pattern} → ${row.upstreamName}」；点「保存全部」后才会写入。移除后，对应模型可能失去可用上游。`,
  })
  if (!ok) return
  drafts.value.splice(index, 1)
  ElMessage.success('已从草稿移除，点「保存全部」后生效')
}

// —— 保存全部 ——
function validateAll(): boolean {
  for (let i = 0; i < drafts.value.length; i++) {
    const r = drafts.value[i]
    if (!r.model_pattern.trim()) {
      ElMessage.warning(`第 ${i + 1} 条：模型名不能为空`)
      return false
    }
    if (!r.upstream_id) {
      ElMessage.warning(`第 ${i + 1} 条：请选择上游`)
      return false
    }
    if (r.weight == null || !(r.weight >= 1)) {
      ElMessage.warning(`第 ${i + 1} 条：权重需 ≥ 1`)
      return false
    }
  }
  return true
}

function toRouteItem(row: RouteRow): RouteItem {
  return {
    model_pattern: row.model_pattern,
    upstream_id: row.upstream_id,
    override_model: row.override_model ?? null,
    priority: row.priority ?? 10,
    weight: row.weight ?? 1,
    enabled: row.enabled ?? true,
    retries: row.retries ?? 2,
    retry_status_codes: row.retry_status_codes ?? [...DEFAULT_RETRY_CODES],
    lock_upstream: row.lock_upstream ?? false,
    sort_order: row.sort_order ?? 0,
    managed_by: row.managed_by ?? null,
  }
}

async function saveAll() {
  if (saving.value) return
  if (!validateAll()) return
  // 保存前对比本地草稿与最近一次后端快照，向用户展示 diff 摘要
  const diff = computeDiff()
  if (diff.added + diff.modified + diff.deleted === 0) {
    ElMessage.info('无任何改动')
    return
  }
  if (drafts.value.length === 0) {
    // 0 条清空沿用原确认文案
    try {
      await ElMessageBox.confirm('当前没有任何路由，保存后会清空线上的全部路由。确定继续？', '保存确认', {
        type: 'warning',
      })
    } catch {
      return
    }
  } else {
    try {
      await ElMessageBox.confirm(
        `检测到改动：新增 ${diff.added} · 修改 ${diff.modified} · 删除 ${diff.deleted}。确定后用当前列表覆盖线上路由。`,
        '保存全部',
        { type: 'warning' },
      )
    } catch {
      return
    }
  }
  saving.value = true
  try {
    const items = drafts.value.map(toRouteItem)
    await routeApi.replaceAll(items)
    ElMessage.success(`已保存 ${items.length} 条路由`)
    await loadData()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    saving.value = false
  }
}

// —— 刷新 / 放弃本地修改 ——
async function refresh() {
  if (!(await confirmIfDirty('当前有未保存的修改，刷新后不会提交，确定继续？'))) return
  await loadData()
  ElMessage.success('已刷新')
}

async function discardLocal() {
  if (dirtyCount.value === 0) {
    ElMessage.info('当前没有未保存的修改')
    return
  }
  try {
    await ElMessageBox.confirm('确定放弃所有未保存的改动？', '放弃改动', { type: 'warning' })
  } catch {
    return
  }
  await loadData()
  ElMessage.success('已放弃本地改动')
}

async function confirmIfDirty(msg: string): Promise<boolean> {
  if (dirtyCount.value === 0) return true
  try {
    await ElMessageBox.confirm(msg, '刷新确认', { type: 'warning' })
    return true
  } catch {
    return false
  }
}

// —— diff ——
function sameFields(a: RouteRow, b: RouteOut): boolean {
  return (
    a.model_pattern.trim() === b.model_pattern &&
    a.upstream_id === b.upstream_id &&
    (a.override_model ?? null) === b.override_model &&
    (a.priority ?? 10) === b.priority &&
    (a.weight ?? 1) === b.weight &&
    (a.enabled ?? true) === b.enabled &&
    (a.retries ?? 2) === b.retries &&
    (a.retry_status_codes ?? DEFAULT_RETRY_CODES).join(',') ===
      (b.retry_status_codes ?? DEFAULT_RETRY_CODES).join(',') &&
    (a.lock_upstream ?? false) === b.lock_upstream &&
    (a.sort_order ?? 0) === b.sort_order
  )
}

const commitById = computed(() => new Map(serverCommit.value.map((c) => [c.id, c])))

function isRowDirty(row: RouteRow): boolean {
  if (!row.id) return true
  const c = commitById.value.get(row.id)
  if (!c) return true
  return !sameFields(row, c)
}

/** 本地草稿相对最近一次后端快照的 diff 摘要：新增 / 修改 / 删除 */
function computeDiff(): { added: number; modified: number; deleted: number } {
  const commitMap = new Map(serverCommit.value.map((c) => [c.id, c]))
  let added = 0
  let modified = 0
  for (const d of drafts.value) {
    const c = d.id ? commitMap.get(d.id) : undefined
    if (!c) {
      // 无 id（本会话新建）或后端快照中已不存在 → 新增
      added++
      continue
    }
    if (!sameFields(d, c)) modified++
  }
  const draftIds = new Set<string>()
  for (const d of drafts.value) {
    if (d.id != null) draftIds.add(d.id)
  }
  const deleted = serverCommit.value.filter((c) => !draftIds.has(c.id)).length
  return { added, modified, deleted }
}
</script>

<style scoped>
.route-count {
  margin-left: 8px;
}
.text-warn {
  color: var(--el-color-warning-dark-2);
}
.cell-inline {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 2px 6px;
  min-width: 0;
}

/* 手机：路由 / 模型卡片 */
.route-cards {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.route-card {
  padding: 12px 14px;
  border: 1px solid var(--nx-border);
  border-radius: var(--nx-radius-lg);
  background: var(--nx-surface);
}
.route-card-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}
.route-card-head .spacer,
.route-card-foot .spacer {
  flex: 1;
}
.route-card-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 10px;
  margin-top: 6px;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
  word-break: break-all;
}
.route-card-tags {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 8px;
}
.route-card-count {
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.route-card-foot {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 10px;
  padding-top: 10px;
  border-top: 1px solid var(--nx-border-subtle);
}

@media (max-width: 839px) {
  /* 手机：模型/路由视图与卡片/列表切换同排，搜索独占一行，操作按钮均分 */
  .routes-toolbar > .el-radio-group {
    flex: 0 1 auto;
  }
  .routes-toolbar > .el-input {
    flex: 1 0 100%;
  }
  .routes-toolbar > .el-button {
    flex: 1 1 0;
    margin-left: 0;
  }
  .routes-toolbar > .hint,
  .routes-toolbar > .diff-summary {
    flex: 1 0 100%;
  }
}

@media (min-width: 1100px) {
  .route-cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(410px, 1fr));
    align-items: start;
  }
}
</style>
