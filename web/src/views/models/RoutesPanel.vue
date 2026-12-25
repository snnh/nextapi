<template>
  <div class="section-body" v-loading="pageLoading && !firstLoad">
    <div class="page-head routes-head">
      <p class="page-desc">{{ MODEL_TAB_COPY.routes.pageDesc }}</p>
      <div class="page-head-actions routes-head-actions">
        <div class="page-head-summary routes-summary">
          <span><b>{{ uniqueModelCount }}</b> 个对外模型</span>
          <span><b>{{ drafts.length }}</b> 条路由</span>
          <span><b>{{ enabledCount }}</b> 条已启用</span>
        </div>
        <el-button :icon="Refresh" @click="refresh">刷新</el-button>
        <el-button type="primary" :icon="Plus" @click="openCreateFromContext">新增路由</el-button>
      </div>
    </div>

    <!-- 联动上下文：从别名 / 上游 / 价格面板带入的模型或上游条件 -->
    <ContextBar :items="contextItems" @clear="clearContext">
      <el-button v-if="contextItems.length" link type="primary" @click="clearAllContext">
        清除全部筛选
      </el-button>
    </ContextBar>

    <el-card shadow="never" class="section-card routes-card">
      <template #header>
        <div class="routes-card-head">
          <div class="routes-card-title">
            <el-radio-group v-model="viewMode" size="small" aria-label="路由视图">
              <el-radio-button value="models">模型总览</el-radio-button>
              <el-radio-button value="routes">路由配置</el-radio-button>
            </el-radio-group>
            <el-popover placement="bottom-start" :width="380" trigger="click">
              <template #reference>
                <button type="button" class="routes-help-btn" aria-label="路由规则说明">
                  <el-icon><QuestionFilled /></el-icon>
                </button>
              </template>
              <div class="routes-help-pop">
                <div class="routes-help-title">请求如何分配到上游</div>
                <p>· 模型名支持 <span class="mono">*</span> 通配；一个模型可以绑定多个上游。</p>
                <p>· 优先级数字越小越先使用，同一优先级内按权重分配流量。</p>
                <p>· 修改先暂存在本地，点「保存全部」后才会覆盖线上路由。</p>
                <p>· 重试、熔断和「锁定上游」在编辑路由时设置；锁定后失败不再重试，也不会切换上游。</p>
              </div>
            </el-popover>
            <span class="hint">
              {{
                viewMode === 'models'
                  ? `${filteredOverviewRows.length} 个模型`
                  : `${filteredRoutes.length} 条路由`
              }}
            </span>
          </div>
          <div class="routes-card-tools">
            <template v-if="viewMode === 'models'">
              <el-input
                v-model="modelKeyword"
                class="search-input"
                placeholder="搜索模型名 / 上游 / 别名"
                aria-label="搜索模型名、上游或别名"
                clearable
                :prefix-icon="Search"
              />
            </template>
            <template v-else>
              <el-input
                v-model="routeKeyword"
                class="search-input"
                placeholder="搜索模型 / 上游"
                aria-label="搜索路由的模型或上游"
                clearable
                :prefix-icon="Search"
              />
              <el-select v-model="routeStatusFilter" class="status-filter" aria-label="路由状态">
                <el-option label="全部状态" value="all" />
                <el-option label="已启用" value="enabled" />
                <el-option label="已停用" value="disabled" />
                <el-option label="未保存改动" value="dirty" />
              </el-select>
            </template>
            <ListViewToggle v-model="listView" />
          </div>
        </div>
      </template>

      <!-- 首次加载：骨架占位；已有数据后的刷新仍走外层 loading 蒙层 -->
      <div v-if="firstLoad" class="route-skeleton" aria-busy="true" aria-label="模型路由加载中">
        <div v-for="i in 5" :key="i" class="route-skeleton-row">
          <div class="route-skeleton-lines">
            <SkeletonBlock width="38%" height="15" />
            <SkeletonBlock width="24%" height="12" />
          </div>
          <SkeletonBlock width="18%" height="12" />
          <SkeletonBlock width="64px" height="24" radius="8px" />
        </div>
      </div>
      <!-- 加载失败：不展示空表格，给出重试入口 -->
      <ErrorState
        v-else-if="listError"
        title="模型路由加载失败"
        :message="listError"
        @retry="loadData"
      />

      <!-- ===== 模型视图：按对外模型名聚合 ===== -->
      <template v-else-if="viewMode === 'models'">
        <div v-if="unpricedModelCount > 0" class="routes-notice" role="region" aria-label="未定价提示">
          <el-icon aria-hidden="true"><WarningFilled /></el-icon>
          <span>{{ unpricedModelCount }} 个模型未定价：仍可调用，但不会计入成本统计</span>
          <el-button link type="primary" @click="gotoUnpriced">去定价</el-button>
        </div>

        <!-- 手机：模型卡片，聚合上游、价格与健康度 -->
        <div v-if="showCards" class="route-cards nx-list-cards">
          <EmptyState v-if="!filteredOverviewRows.length" :title="modelsEmptyTitle" :description="modelsEmptyText">
            <template #actions>
              <el-button v-if="hasOverviewFilter" @click="clearOverviewFilters">清空筛选</el-button>
              <el-button type="primary" :icon="Plus" @click="openCreateFromContext">新增路由</el-button>
            </template>
          </EmptyState>
          <article v-for="row in pagedOverviewRows" :key="row.model" class="route-card nx-list-card">
            <div class="route-card-head">
              <CopyText :text="row.model" :truncate="26" />
              <el-tag v-if="row.wildcard" size="small" type="warning" effect="plain">通配</el-tag>
              <el-tag v-if="row.autoManaged" size="small" type="primary" effect="plain">自动</el-tag>
            </div>
            <div v-if="row.upstreamNames.length" class="route-card-upstreams">
              <button
                v-for="n in row.upstreamNames.slice(0, 3)"
                :key="n"
                type="button"
                class="card-upstream-link"
                :disabled="!upstreamIdByName(row, n)"
                :title="`查看上游配置：${n}`"
                :aria-label="`查看上游 ${n} 配置`"
                @click="gotoUpstream(upstreamIdByName(row, n))"
              >
                {{ n }}
              </button>
              <span v-if="row.upstreamNames.length > 3" class="route-card-count">
                +{{ row.upstreamNames.length - 3 }}
              </span>
            </div>
            <div class="route-card-tags">
              <button
                type="button"
                class="tag-link"
                :title="priceActionTitle(row)"
                :aria-label="`配置模型 ${row.model} 的价格`"
                @click="openPriceForRow(row)"
              >
                <el-tag :type="priceTagType(row.priceState)" size="small" effect="plain">
                  {{ priceLabel(row.priceState) }}
                </el-tag>
              </button>
              <el-tag :type="healthTagType(row.health)" size="small" effect="plain" :title="row.healthText">
                {{ healthLabel(row.health) }}
              </el-tag>
              <span class="route-card-count" :class="{ 'text-warn': row.enabledCount === 0 }">
                路由 {{ row.enabledCount }}/{{ row.totalCount }}
              </span>
              <button
                v-if="row.aliases.length"
                type="button"
                class="route-card-count route-card-link"
                :title="`查看模型 ${row.model} 的别名`"
                :aria-label="`查看模型 ${row.model} 的别名`"
                @click="gotoAliases(row.model)"
              >
                别名 {{ row.aliases.length }}
              </button>
            </div>
            <div class="route-card-foot">
              <el-button
                v-if="row.priceState === 'unpriced' || row.priceState === 'partial'"
                size="small"
                link
                type="primary"
                @click="openPriceForRow(row)"
              >
                去定价
              </el-button>
              <span class="spacer" />
              <el-button size="small" @click="openDetail(row)">查看详情</el-button>
            </div>
          </article>
        </div>

        <el-table v-else :data="pagedOverviewRows" size="small">
          <template #empty>
            <EmptyState :title="modelsEmptyTitle" :description="modelsEmptyText">
              <template #actions>
                <el-button v-if="hasOverviewFilter" @click="clearOverviewFilters">清空筛选</el-button>
                <el-button type="primary" :icon="Plus" @click="openCreateFromContext">新增路由</el-button>
              </template>
            </EmptyState>
          </template>

          <el-table-column
            label="对外模型名"
            :min-width="isNarrow ? 110 : isCompact ? 180 : isTablet ? 200 : isDense ? 215 : 230"
            :show-overflow-tooltip="!isNarrow"
          >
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
                <button
                  v-for="n in row.upstreamNames.slice(0, 2)"
                  :key="n"
                  type="button"
                  class="tag-link"
                  :disabled="!upstreamIdByName(row, n)"
                  :title="`查看上游配置：${n}`"
                  :aria-label="`查看上游 ${n} 配置`"
                  @click="gotoUpstream(upstreamIdByName(row, n))"
                >
                  <el-tag size="small" effect="plain">{{ n }}</el-tag>
                </button>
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
              <el-tooltip :content="priceActionTitle(row)" placement="top">
                <button
                  type="button"
                  class="tag-link"
                  :aria-label="`配置模型 ${row.model} 的价格`"
                  @click="openPriceForRow(row)"
                >
                  <el-tag :type="priceTagType(row.priceState)" size="small" effect="plain">
                    {{ priceLabel(row.priceState) }}
                  </el-tag>
                </button>
              </el-tooltip>
            </template>
          </el-table-column>

          <el-table-column v-if="!isNarrow && !isTablet && !isDense" label="别名" width="80" align="center">
            <template #default="{ row }">
              <el-button
                v-if="row.aliases.length"
                link
                type="primary"
                :aria-label="`查看模型 ${row.model} 的 ${row.aliases.length} 个别名`"
                @click="gotoAliases(row.model)"
              >
                {{ row.aliases.length }}
              </el-button>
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
      </template>

      <!-- ===== 路由视图：编辑草稿 ===== -->
      <template v-else>
        <div v-if="diffTotal > 0" class="routes-dirty-bar" role="region" aria-label="待保存的路由改动">
          <span class="routes-dirty-dot" aria-hidden="true" />
          <span class="routes-dirty-text">
            待保存：新增 <b>{{ draftDiff.added }}</b> · 修改 <b>{{ draftDiff.modified }}</b> · 删除
            <b>{{ draftDiff.deleted }}</b>
          </span>
          <span class="spacer" />
          <span class="hint">{{ diffTotal }} 条改动未保存</span>
          <el-button size="small" @click="discardLocal">放弃改动</el-button>
          <el-button size="small" type="primary" :loading="saving" @click="saveAll">
            保存全部改动（{{ drafts.length }} 条）
          </el-button>
        </div>

        <!-- 手机：路由草稿卡片，保留启用、编辑与删除 -->
        <div v-if="showCards" class="route-cards nx-list-cards">
          <EmptyState v-if="!filteredRoutes.length" :title="routesEmptyTitle" :description="routesEmptyDesc">
            <template #actions>
              <el-button v-if="hasRouteFilter" @click="clearRouteFilters">清空筛选</el-button>
              <el-button type="primary" :icon="Plus" @click="openCreateFromContext">新增路由</el-button>
            </template>
          </EmptyState>
          <article v-for="row in pagedRoutes" :key="rowKey(row)" class="route-card nx-list-card">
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
            <div class="route-card-meta">
              <button
                v-if="row.upstream_id"
                type="button"
                class="card-upstream-link"
                :title="`查看上游配置：${row.upstreamName}`"
                :aria-label="`查看上游 ${row.upstreamName} 配置`"
                @click="gotoUpstream(row.upstream_id)"
              >
                {{ row.upstreamName }}
              </button>
            </div>
            <div class="route-card-meta">
              优先级 {{ row.priority }} · 权重 {{ row.weight }} · 重试 {{ row.retries }}
              <template v-if="row.override_model"> · 覆盖 {{ row.override_model }}</template>
            </div>
            <div class="route-card-foot">
              <el-button
                v-if="priceableModel(row)"
                size="small"
                link
                type="primary"
                @click="openRoutePricing(row)"
              >
                定价
              </el-button>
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
                <el-button type="primary" :icon="Plus" @click="openCreateFromContext">新增路由</el-button>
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

          <el-table-column
            v-if="!isNarrow && !isTablet"
            label="上游"
            min-width="180"
            show-overflow-tooltip
          >
            <template #default="{ row }">
              <el-button
                link
                type="primary"
                class="cell-link-btn"
                :title="`查看上游配置：${row.upstreamName}`"
                @click="gotoUpstream(row.upstream_id)"
              >
                {{ row.upstreamName }}
              </el-button>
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

          <!-- 操作列：窄屏收进下拉菜单 -->
          <el-table-column
            label="操作"
            :width="isNarrow ? 80 : 150"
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
                    <el-dropdown-item command="price" :disabled="!priceableModel(row)">
                      配置价格
                    </el-dropdown-item>
                    <el-dropdown-item command="upstream">查看上游配置</el-dropdown-item>
                    <el-dropdown-item command="delete" divided>删除</el-dropdown-item>
                  </el-dropdown-menu>
                </template>
              </el-dropdown>
              <template v-else>
                <el-button size="small" link type="primary" @click="openEditRoute(row)">编辑</el-button>
                <el-button
                  v-if="priceableModel(row)"
                  size="small"
                  link
                  type="primary"
                  @click="openRoutePricing(row)"
                >
                  定价
                </el-button>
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
      </template>
    </el-card>

    <!-- 新增 / 编辑路由：右侧抽屉 + 分区，和上游 / 价格表单保持同一套节奏 -->
    <el-drawer
      v-model="dialogVisible"
      :title="dialogTitle"
      :size="isNarrow ? '100%' : 'min(600px, 92vw)'"
      class="drawer-form"
      :close-on-click-modal="false"
      destroy-on-close
      :before-close="(done: () => void) => dirtyGuard.confirmClose(done)"
    >
      <el-form
        ref="formRef"
        :model="form"
        :rules="rules"
        label-position="top"
        class="route-form"
        scroll-to-error
        @submit.prevent
      >
        <nav class="nx-form-nav" aria-label="表单分区">
          <el-button link size="small" @click="scrollToSection('route-basic')">基础</el-button>
          <el-button link size="small" @click="scrollToSection('route-params')">路由参数</el-button>
          <el-button link size="small" @click="scrollToSection('route-retry')">重试 / 熔断</el-button>
        </nav>

        <section id="route-basic" class="nx-form-section">
          <div class="nx-form-section-head">
            <div>
              <h3>基础</h3>
              <p>先选择上游，再决定对外模型名；默认原样转发，需要改名时再指定上游模型</p>
            </div>
          </div>

          <el-form-item label="上游" prop="upstream_id">
            <el-select
              class="w-full"
              v-model="form.upstream_id"
              filterable
              placeholder="请选择上游"
              @change="onUpstreamChange"
            >
              <el-option v-for="u in upstreams" :key="u.id" :value="u.id" :label="u.name" />
            </el-select>
            <div v-if="!upstreams.length" class="nx-form-hint">
              还没有可用上游，
              <el-button link type="primary" size="small" @click="goAddUpstreamFromDialog">
                先去添加上游
              </el-button>
            </div>
          </el-form-item>

          <el-form-item label="上游模型" prop="source_model">
            <el-select
              v-model="form.source_model"
              class="w-full"
              filterable
              clearable
              allow-create
              default-first-option
              :disabled="!form.upstream_id"
              :loading="modelsLoading"
              :placeholder="sourceModelPlaceholder"
              no-data-text="暂无模型列表，可点下方「刷新模型列表」或直接输入；留空则原样转发"
              @change="onSourceModelChange"
            >
              <el-option v-for="m in modelOptions" :key="m" :label="m" :value="m" />
            </el-select>
            <div class="nx-form-hint">
              留空表示按请求中的模型名原样转发；选择或输入上游模型且与「对外模型名」不同时改写上游模型。
              <el-button
                link
                type="primary"
                size="small"
                :loading="modelsLoading"
                :disabled="!form.upstream_id"
                @click="refreshUpstreamModels()"
              >
                刷新模型列表
              </el-button>
            </div>
            <div v-if="modelsError" class="nx-form-hint nx-form-hint-error">
              拉取上游模型失败：{{ modelsError }}（仍可手动输入模型名）
            </div>
          </el-form-item>

          <el-form-item label="对外模型名" prop="model_pattern">
            <el-input
              v-model="form.model_pattern"
              placeholder="调用方使用的模型名，支持 * 通配（如 gpt-4*）"
              clearable
              @input="onPatternInput"
            />
            <div class="nx-form-hint">
              <template v-if="renamePreview">
                调用方请求 <span class="mono">{{ form.model_pattern.trim() || '…' }}</span>
                → 上游 <span class="mono">{{ form.source_model.trim() }}</span>（自动写入上游模型覆盖）
              </template>
              <template v-else-if="!form.source_model.trim()">
                当前不改写上游模型：请求模型名原样转发，支持 <span class="mono">*</span> 通配。
              </template>
              <template v-else>
                与上游模型同名时直接转发；需要改名时修改这里，会自动把所选上游模型写入上游模型覆盖。
              </template>
            </div>
          </el-form-item>
        </section>

        <section id="route-params" class="nx-form-section">
          <div class="nx-form-section-head">
            <div>
              <h3>路由参数</h3>
              <p>多个上游时按优先级与权重分配请求</p>
            </div>
          </div>
          <div class="nx-form-grid">
            <el-form-item label="优先级" prop="priority">
              <el-input-number class="w-full" v-model="form.priority" :min="0" :step="1" :precision="0" />
              <div class="nx-form-hint">数字越小越先使用</div>
            </el-form-item>

            <el-form-item label="权重" prop="weight">
              <el-input-number class="w-full" v-model="form.weight" :min="1" :step="1" :precision="0" />
              <div class="nx-form-hint">同优先级内按权重分流</div>
            </el-form-item>

            <el-form-item label="启用" prop="enabled">
              <div class="nx-switch-line">
                <el-switch v-model="form.enabled" />
                <span class="nx-form-hint">关闭后请求不会再分配到该路由</span>
              </div>
            </el-form-item>

            <el-form-item label="排序" prop="sort_order">
              <el-input-number class="w-full" v-model="form.sort_order" :min="0" :step="1" :precision="0" />
              <div class="nx-form-hint">用于同优先级内的故障转移顺序</div>
            </el-form-item>
          </div>
        </section>

        <section id="route-retry" class="nx-form-section">
          <div class="nx-form-section-head">
            <div>
              <h3>重试 / 熔断</h3>
              <p>失败后的重试与锁定上游行为</p>
            </div>
          </div>
          <div class="nx-form-grid">
            <el-form-item label="重试次数" prop="retries">
              <el-input-number class="w-full" v-model="form.retries" :min="0" :step="1" :precision="0" />
              <div class="nx-form-hint">请求失败后最多重试几次</div>
            </el-form-item>

            <el-form-item label="锁定上游" prop="lock_upstream">
              <div class="nx-switch-line">
                <el-switch v-model="form.lock_upstream" />
                <span class="nx-form-hint">失败时不再重试，也不切换上游</span>
              </div>
            </el-form-item>

            <el-form-item class="nx-form-grid-full" label="重试状态码" prop="retry_status_codes">
              <el-input
                v-model="form.retry_status_codes"
                placeholder="逗号分隔，留空使用默认值"
                clearable
                @blur="warnIgnoredStatusCodes"
              />
              <div class="nx-form-hint">留空使用默认值 429、500、502、503、504。</div>
            </el-form-item>
          </div>
        </section>
      </el-form>

      <template #footer>
        <el-button @click="onCancelDialog">取消</el-button>
        <el-button type="primary" :loading="saving" @click="submitDialog">保存</el-button>
      </template>
    </el-drawer>

    <!-- 模型详情抽屉（模型视图） -->
    <ModelDetailDrawer
      v-model:visible="detailVisible"
      :row="detailRow"
      :upstreams="upstreams"
      @edit-route="onEditRoute"
      @add-route="onAddRoute"
      @goto-pricing="gotoPricing"
      @goto-aliases="gotoAliases"
      @edit-pricing="editPricingForRoute"
      @goto-upstream="gotoUpstream"
      @add-alias="addAliasForModel"
    />
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRoute, useRouter } from 'vue-router'
import { ElMessage, type FormInstance, type FormRules } from 'element-plus'
import { Plus, ArrowDown, QuestionFilled, Refresh, Search, WarningFilled } from '@element-plus/icons-vue'
import { aliasApi, pricingApi, routeApi, upstreamApi } from '@/api'
import { errMsg } from '@/api/http'
import CopyText from '@/components/common/CopyText.vue'
import ModelDetailDrawer from '@/components/models/ModelDetailDrawer.vue'
import ContextBar, { type ContextBarItem } from '@/components/common/ContextBar.vue'
import ErrorState from '@/components/common/ErrorState.vue'
import EmptyState from '@/components/common/EmptyState.vue'
import ListViewToggle from '@/components/common/ListViewToggle.vue'
import TablePager from '@/components/common/TablePager.vue'
import SkeletonBlock from '@/components/common/SkeletonBlock.vue'
import { useDirtyGuard } from '@/composables/useDirtyGuard'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { useListView } from '@/composables/useListView'
import { useModelBadges } from '@/composables/useModelBadges'
import { MODEL_TAB_COPY } from './modelCopy'
import { confirmDanger } from '@/utils/confirm'
import { scrollToSection } from '@/utils/scroll'
import { fmtTime } from '@/utils/format'
import {
  buildModelOverview,
  effectiveModelId,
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
/** 首屏骨架：首次加载且尚无路由草稿时使用 */
const firstLoad = computed(() => pageLoading.value && drafts.value.length === 0 && !listError.value)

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
  if (command === 'upstream') {
    gotoUpstream(row.upstream_id)
    return
  }
  const index = routeIndexOf(row)
  if (index < 0) return
  if (command === 'edit') openEdit(index)
  else if (command === 'price') openRoutePricing(row)
  else if (command === 'delete') removeRow(index)
}

// —— 模型视图状态 ——
const router = useRouter()
const route = useRoute()
const viewMode = ref<'models' | 'routes'>('models')
const modelKeyword = ref('')
const detailVisible = ref(false)
const detailRow = ref<ModelOverviewRow | null>(null)

// —— 跨子页联动上下文：模型 / 上游由别名、上游或价格面板带入 ——
const contextModel = computed(() => {
  const raw = route.query.model
  return typeof raw === 'string' ? raw.trim() : ''
})
const contextUpstreamRaw = computed(() => {
  const raw = route.query.upstream
  return typeof raw === 'string' ? raw.trim() : ''
})
/** 兼容手填/外部传入上游名称：优先按 id 匹配，名称在列表加载后归一为 id */
const contextUpstreamId = computed(() => {
  const raw = contextUpstreamRaw.value
  if (!raw) return ''
  const byId = upstreams.value.find((u) => u.id === raw)
  if (byId) return byId.id
  const byName = upstreams.value.find((u) => u.name === raw)
  return byName ? byName.id : raw
})
const contextUpstreamName = computed(() => {
  const raw = contextUpstreamRaw.value
  if (!raw) return ''
  const row = upstreams.value.find((u) => u.id === raw) || upstreams.value.find((u) => u.name === raw)
  return row?.name || raw
})
const contextItems = computed<ContextBarItem[]>(() => {
  const items: ContextBarItem[] = []
  if (contextModel.value) items.push({ key: 'model', label: '模型', value: contextModel.value })
  if (contextUpstreamId.value) {
    items.push({ key: 'upstream', label: '上游', value: contextUpstreamName.value })
  }
  return items
})

function applyModeFromQuery() {
  const raw = route.query.mode
  if (raw === 'routes' || raw === 'models') viewMode.value = raw
}
watch(() => route.query.mode, applyModeFromQuery, { immediate: true })

// 手动切换模型总览 / 路由配置时同步 URL，刷新/分享与当前视图一致
watch(viewMode, (mode) => {
  const desired = mode === 'routes' ? 'routes' : ''
  const current = typeof route.query.mode === 'string' ? route.query.mode : ''
  if (current === desired) return
  const q: Record<string, string> = {}
  for (const [k, v] of Object.entries(route.query)) {
    const val = Array.isArray(v) ? v[0] : v
    if (k === 'mode') continue
    if (typeof val === 'string' && val !== '') q[k] = val
  }
  if (desired) q.mode = desired
  router.replace({ query: q })
})

function removeQueryKeys(keys: string[]) {
  let changed = false
  const q: Record<string, string> = {}
  for (const [k, v] of Object.entries(route.query)) {
    const val = Array.isArray(v) ? v[0] : v
    if (keys.includes(k)) {
      changed = true
      continue
    }
    if (typeof val === 'string' && val !== '') q[k] = val
  }
  if (changed) router.replace({ query: q })
}

function clearContext(key: string) {
  removeQueryKeys([key])
}

function clearAllContext() {
  modelKeyword.value = ''
  routeKeyword.value = ''
  removeQueryKeys(['model', 'upstream'])
}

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

const hasOverviewFilter = computed(
  () => modelKeyword.value.trim() !== '' || !!contextModel.value || !!contextUpstreamId.value,
)

const filteredOverviewRows = computed(() => {
  let rows = overviewRows.value
  if (contextModel.value) {
    const target = contextModel.value
    rows = rows.filter(
      (r) => r.model === target || r.routes.some((rt) => effectiveModelId(rt) === target),
    )
  }
  if (contextUpstreamId.value) {
    rows = rows.filter((r) => r.routes.some((rt) => rt.upstream_id === contextUpstreamId.value))
  }
  const kw = modelKeyword.value.trim().toLowerCase()
  if (!kw) return rows
  return rows.filter(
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
watch([modelKeyword, modelsPageSize, contextModel, contextUpstreamId], () => {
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
  () =>
    routeKeyword.value.trim() !== '' ||
    routeStatusFilter.value !== 'all' ||
    !!contextModel.value ||
    !!contextUpstreamId.value,
)
const filteredRoutes = computed(() => {
  const kw = routeKeyword.value.trim().toLowerCase()
  return drafts.value.filter((row) => {
    if (contextModel.value) {
      const effective = row.override_model?.trim() || row.model_pattern
      if (row.model_pattern !== contextModel.value && effective !== contextModel.value) return false
    }
    if (contextUpstreamId.value && row.upstream_id !== contextUpstreamId.value) return false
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
watch([routeKeyword, routeStatusFilter, routesPageSize, contextModel, contextUpstreamId], () => {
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
  hasRouteFilter.value ? '调整关键词、状态或清除联动筛选后再试。' : '点击「新增路由」创建第一条路由。',
)
function clearRouteFilters() {
  routeKeyword.value = ''
  routeStatusFilter.value = 'all'
  removeQueryKeys(['model', 'upstream'])
}

const modelsEmptyTitle = computed(() => (hasOverviewFilter.value ? '没有匹配的模型' : '还没有模型'))
const modelsEmptyText = computed(() =>
  hasOverviewFilter.value
    ? '换个关键词，或清空筛选后再试。'
    : '新增一条路由，把对外模型名绑定到上游。',
)
function clearOverviewFilters() {
  modelKeyword.value = ''
  removeQueryKeys(['model', 'upstream'])
}

/** 未配 / 部分配价格的模型数（用于工具栏提示） */
const unpricedModelCount = computed(
  () =>
    filteredOverviewRows.value.filter(
      (r) => r.priceState === 'unpriced' || r.priceState === 'partial',
    ).length,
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

function priceActionTitle(row: ModelOverviewRow): string {
  const base = priceTooltip(row)
  if (row.priceState === 'unpriced' || row.priceState === 'partial') return `${base}；点击前往定价`
  return `${base}；点击查看价格规则`
}

/** 模型总览行里的上游名 → 上游 id（同名上游取第一条路由的 id） */
function upstreamIdByName(row: ModelOverviewRow, name: string): string {
  return row.routes.find((r) => r.upstream_name === name)?.upstream_id ?? ''
}

function gotoUpstream(upstreamId: string) {
  if (!upstreamId) return
  detailVisible.value = false
  router.push({ name: 'models', query: { tab: 'upstreams', upstream: upstreamId } })
}

function gotoUnpriced() {
  const query: Record<string, string> = { tab: 'pricing', sub: 'unpriced' }
  if (contextUpstreamId.value) query.upstream = contextUpstreamId.value
  if (contextModel.value) {
    // 未定价列表按实际模型 ID（override_model 优先）筛选；多实际模型时不强行收窄
    const effective = new Set(
      filteredOverviewRows.value
        .flatMap((r) => r.routes.map((rt) => effectiveModelId(rt)))
        .filter((m) => !!m && !m.includes('*')),
    )
    if (effective.size === 1) query.model = [...effective][0]
    else if (effective.size === 0 && !contextModel.value.includes('*')) query.model = contextModel.value
  }
  router.push({ name: 'models', query })
}

/** 模型总览点击价格标签：未定价直接带上下文去定价；已定价查看规则 */
function openPriceForRow(row: ModelOverviewRow) {
  if (!row.routes.length) return
  const shouldEdit = row.priceState === 'unpriced' || row.priceState === 'partial'
  const target =
    (shouldEdit ? row.routes.find((r) => row.priceByRoute[r.id] === false) : undefined) ??
    row.routes[0]
  const model = effectiveModelId(target)
  const query: Record<string, string> = { tab: 'pricing', model }
  if (shouldEdit && !model.includes('*')) {
    query.upstream = target.upstream_id
    query.edit = '1'
  }
  router.push({ name: 'models', query })
}

function priceableModel(row: RouteRow): boolean {
  const model = row.override_model?.trim() || row.model_pattern
  return !!model && !model.includes('*')
}

/** 路由配置行内“定价”：直接带着上游与模型打开按模型定价弹窗 */
function openRoutePricing(row: RouteRow) {
  if (!priceableModel(row)) return
  const model = row.override_model?.trim() || row.model_pattern
  router.push({
    name: 'models',
    query: { tab: 'pricing', model, upstream: row.upstream_id, edit: '1' },
  })
}

/** 模型详情抽屉里按路由配置价格 */
function editPricingForRoute(modelId: string, upstreamId: string) {
  detailVisible.value = false
  router.push({
    name: 'models',
    query: { tab: 'pricing', model: modelId, upstream: upstreamId, edit: '1' },
  })
}

/** 模型详情抽屉里直接新增指向该模型的别名 */
function addAliasForModel(model: string) {
  detailVisible.value = false
  router.push({ name: 'models', query: { tab: 'aliases', model, new: '1' } })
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
  const row = overviewRows.value.find((r) => r.model === model)
  const effective = new Set(row?.routes.map((r) => effectiveModelId(r)) ?? [])
  const target = effective.size === 1 ? [...effective][0] : model
  detailVisible.value = false
  router.push({ name: 'models', query: { tab: 'pricing', model: target } })
}

function gotoAliases(model: string) {
  detailVisible.value = false
  router.push({ name: 'models', query: { tab: 'aliases', model } })
}

/** 路由表单里没有上游时：确认丢弃草稿后跳到上游页添加 */
function goAddUpstreamFromDialog() {
  dirtyGuard.confirmThen(() => {
    dialogVisible.value = false
    router.push({ name: 'models', query: { tab: 'upstreams' } })
  })
}

// —— 弹窗状态 ——
const dialogVisible = ref(false)
const dialogIndex = ref(-1)
const isEdit = ref(false)

interface FormState {
  /** 对外模型名（调用方请求时使用的名称；可与上游模型不同） */
  model_pattern: string
  upstream_id: string
  /** 上游模型（实际模型名；保存时若与对外模型名不同则写入 override_model） */
  source_model: string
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
    source_model: '',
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
  upstream_id: [{ required: true, message: '请选择上游', trigger: 'change' }],
  model_pattern: [{ required: true, message: '请输入对外模型名', trigger: 'blur' }],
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

/** 常驻差异摘要：新增 / 修改 / 删除；删除全部路由时也能提前看到影响 */
const draftDiff = computed(() => computeDiff())
const diffTotal = computed(
  () => draftDiff.value.added + draftDiff.value.modified + draftDiff.value.deleted,
)
const { routeDirty, routeRevision } = useModelBadges()

/** 未保存的路由草稿：离开页面 / 关闭标签前二次确认，避免静默丢失（含纯删除改动） */
async function confirmLeaveDrafts(): Promise<boolean> {
  if (diffTotal.value === 0) return true
  return confirmDanger({
    title: '未保存的路由改动',
    message: `有 ${diffTotal.value} 条路由改动尚未保存，离开后这些改动将被丢弃且不可恢复。`,
    confirmText: '丢弃并离开',
  })
}

function onBeforeUnload(e: BeforeUnloadEvent) {
  if (diffTotal.value === 0) return
  e.preventDefault()
  e.returnValue = ''
}

onBeforeRouteLeave(() => confirmLeaveDrafts())

watch(
  diffTotal,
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

// 上游弹窗移除/同步模型会改线上路由：草稿干净时自动刷新；有草稿时由上游弹窗提前拦截
watch(routeRevision, () => {
  if (diffTotal.value === 0) void loadData()
})

// —— 上游模型选项：先选模型本身，再决定对外模型名 ——
const fetchedModels = ref<{ upstreamId: string; names: string[] }>({ upstreamId: '', names: [] })
let modelsFetchSeq = 0
const modelsLoading = ref(false)
const modelsError = ref('')
/** 对外模型名是否被用户手动改过；未改过时选择上游模型会自动同步对外名 */
const patternTouched = ref(false)

const selectedUpstream = computed(() => upstreams.value.find((u) => u.id === form.upstream_id))

const modelOptions = computed<string[]>(() => {
  const set = new Set<string>()
  const id = form.upstream_id
  if (id) {
    for (const m of selectedUpstream.value?.models_cache ?? []) if (typeof m === 'string' && m) set.add(m)
    for (const r of drafts.value) {
      if (r.upstream_id !== id) continue
      const m = r.override_model?.trim() || r.model_pattern.trim()
      if (m) set.add(m)
    }
    if (fetchedModels.value.upstreamId === id) {
      for (const m of fetchedModels.value.names) if (m) set.add(m)
    }
  }
  const current = form.source_model.trim()
  if (current) set.add(current)
  return [...set].sort((a, b) => a.localeCompare(b))
})

const sourceModelPlaceholder = computed(() => {
  if (!form.upstream_id) return '请先选择上游'
  if (modelsLoading.value) return '正在拉取模型列表…'
  return modelOptions.value.length
    ? '选择上游模型（留空则原样转发）'
    : '留空原样转发；暂无模型列表，可刷新或直接输入'
})

const renamePreview = computed(() => {
  const pattern = form.model_pattern.trim()
  const source = form.source_model.trim()
  return !!pattern && !!source && pattern !== source
})

async function refreshUpstreamModels(id = form.upstream_id) {
  if (!id) return
  const seq = ++modelsFetchSeq
  modelsLoading.value = true
  modelsError.value = ''
  try {
    const resp = await upstreamApi.fetchModels(id)
    if (seq !== modelsFetchSeq) return
    fetchedModels.value = { upstreamId: id, names: resp.items.map((i) => i.name) }
  } catch (e) {
    if (seq !== modelsFetchSeq) return
    modelsError.value = errMsg(e)
  } finally {
    if (seq === modelsFetchSeq) modelsLoading.value = false
  }
}

/** 某个上游当前可选的上游模型名（缓存 + 已有路由 + 本次手动拉取） */
function upstreamModelNames(id: string): Set<string> {
  const names = new Set<string>()
  const up = upstreams.value.find((u) => u.id === id)
  for (const m of up?.models_cache ?? []) if (typeof m === 'string' && m) names.add(m)
  for (const r of drafts.value) {
    if (r.upstream_id !== id) continue
    const m = r.override_model?.trim() || r.model_pattern.trim()
    if (m) names.add(m)
  }
  if (fetchedModels.value.upstreamId === id) {
    for (const m of fetchedModels.value.names) if (m) names.add(m)
  }
  return names
}

/**
 * 切换上游：只清本地缓存状态，不自动向供应商发起实时拉取（由「刷新模型列表」显式触发）。
 * preserveSource=true 用于打开弹窗回填，避免把上下文预填/已有覆盖模型误清掉。
 */
function onUpstreamChange(id: string, preserveSource = false) {
  modelsError.value = ''
  modelsFetchSeq++
  modelsLoading.value = false
  if (fetchedModels.value.upstreamId !== id) fetchedModels.value = { upstreamId: '', names: [] }
  if (!id) {
    if (!preserveSource) form.source_model = ''
    return
  }
  if (preserveSource) return
  const source = form.source_model.trim()
  if (!source) return
  // 换上游后原上游模型名在新上游不存在时清掉，避免误保存旧模型覆盖
  if (!upstreamModelNames(id).has(source)) {
    form.source_model = ''
    if (!patternTouched.value) form.model_pattern = ''
  }
}

function onSourceModelChange(val: string) {
  if (!val) return
  if (!patternTouched.value || !form.model_pattern.trim()) {
    form.model_pattern = val
    patternTouched.value = false
  }
}

function onPatternInput() {
  patternTouched.value = true
}

// —— 弹窗打开 / 回填 ——
/** 从当前联动上下文预填新增路由：带上模型名与上游，少填两个字段 */
function openCreateFromContext() {
  const prefill: Partial<FormState> = {}
  if (contextModel.value) prefill.model_pattern = contextModel.value
  if (contextUpstreamId.value && upstreams.value.some((u) => u.id === contextUpstreamId.value)) {
    prefill.upstream_id = contextUpstreamId.value
  }
  openCreate(prefill)
}

function openCreate(prefill?: Partial<FormState>) {
  isEdit.value = false
  dialogIndex.value = -1
  const base = { ...defaultForm(), ...(prefill ?? {}) }
  Object.assign(form, base)
  patternTouched.value = !!base.model_pattern
  dirtyGuard.snapshot()
  dialogVisible.value = true
  if (form.upstream_id) onUpstreamChange(form.upstream_id, true)
}

function openEdit(index: number) {
  const row = drafts.value[index]
  if (!row) return
  isEdit.value = true
  dialogIndex.value = index
  Object.assign(form, {
    model_pattern: row.model_pattern,
    upstream_id: row.upstream_id,
    source_model: row.override_model?.trim() || '',
    priority: row.priority ?? 10,
    weight: row.weight ?? 1,
    enabled: row.enabled ?? true,
    retries: row.retries ?? 2,
    retry_status_codes: codesToText(row.retry_status_codes),
    lock_upstream: row.lock_upstream ?? false,
    sort_order: row.sort_order ?? 0,
  })
  // 编辑已有路由时不自动改对外名，避免换上游模型时误改对外名称
  patternTouched.value = true
  dirtyGuard.snapshot()
  dialogVisible.value = true
  if (form.upstream_id) onUpstreamChange(form.upstream_id, true)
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
  const pattern = f.model_pattern.trim()
  const source = f.source_model.trim()
  return {
    model_pattern: pattern,
    upstream_id: f.upstream_id,
    // 对外名与上游模型不同时写入覆盖；相同则直接透传请求中的模型名
    override_model: source && source !== pattern ? source : null,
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
    // 0 条清空沿用原确认文案（红色危险按钮 + 不可点遮罩关闭）
    const ok = await confirmDanger({
      title: '保存全部',
      message: '当前没有任何路由，保存后会清空线上的全部路由，且不可恢复。确定继续？',
      confirmText: '清空并保存',
    })
    if (!ok) return
  } else {
    const ok = await confirmDanger({
      title: '保存全部',
      message: `检测到改动：新增 ${diff.added} · 修改 ${diff.modified} · 删除 ${diff.deleted}。确定后用当前列表覆盖线上全部路由，被移除的路由会立刻失效。`,
      confirmText: '覆盖线上路由',
    })
    if (!ok) return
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
  if (diffTotal.value > 0) {
    const ok = await confirmDanger({
      title: '刷新确认',
      message: `当前有 ${diffTotal.value} 条未保存的修改，刷新后这些改动会被线上配置覆盖且不可恢复。`,
      confirmText: '刷新并丢弃改动',
    })
    if (!ok) return
  }
  await loadData()
}

async function discardLocal() {
  if (diffTotal.value === 0) {
    ElMessage.info('当前没有未保存的修改')
    return
  }
  const ok = await confirmDanger({
    title: '放弃改动',
    message: `将放弃 ${diffTotal.value} 条未保存的路由改动，恢复为线上当前配置，且不可恢复。`,
    confirmText: '放弃改动',
  })
  if (!ok) return
  await loadData()
  ElMessage.success('已放弃本地改动')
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
  color: var(--nx-warning-strong);
}
.cell-inline {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 2px 6px;
  min-width: 0;
}

/* 手机：路由 / 模型卡片 */
.route-skeleton {
  display: flex;
  flex-direction: column;
}
.route-skeleton-row {
  display: flex;
  align-items: center;
  gap: var(--nx-space-4);
  padding: 13px 4px;
  border-bottom: 1px solid var(--nx-border-subtle);
}
.route-skeleton-lines {
  display: flex;
  flex: 1;
  min-width: 0;
  flex-direction: column;
  gap: 6px;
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

.routes-head-actions {
  gap: var(--nx-space-3);
}
.routes-summary {
  gap: var(--nx-space-3);
}
.routes-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--nx-space-3);
  flex-wrap: wrap;
}
.routes-card-title {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  flex-wrap: wrap;
  min-width: 0;
}
.routes-card-tools {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  flex-wrap: wrap;
}
.status-filter {
  width: 140px;
}
.routes-help-btn {
  display: inline-grid;
  place-items: center;
  width: 26px;
  height: 26px;
  padding: 0;
  border: 0;
  border-radius: var(--nx-radius-round);
  background: transparent;
  color: var(--nx-text-3);
  font-size: var(--nx-font-body);
  cursor: pointer;
  transition: background-color var(--nx-dur-fast) var(--nx-ease),
    color var(--nx-dur-fast) var(--nx-ease);
}
.routes-help-btn:hover {
  background: var(--nx-hover);
  color: var(--nx-accent);
}
.routes-help-btn:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: 1px;
}
.routes-help-pop {
  color: var(--nx-text-2);
  font-size: var(--nx-font-small);
  line-height: 1.7;
}
.routes-help-title {
  margin-bottom: 6px;
  color: var(--nx-text);
  font-weight: 600;
}
.routes-help-pop p {
  margin: 0 0 4px;
}
.routes-notice {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  flex-wrap: wrap;
  margin-bottom: var(--nx-space-3);
  padding: 8px 12px;
  border: 1px solid var(--nx-warning-border);
  border-radius: var(--nx-radius-md);
  background: var(--nx-warning-soft);
  color: var(--nx-warning-strong);
  font-size: var(--nx-font-small);
  line-height: 1.5;
}
.routes-notice .el-icon {
  flex: none;
  color: var(--nx-warning);
}
.routes-dirty-bar {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  flex-wrap: wrap;
  margin-bottom: var(--nx-space-3);
  padding: 8px 12px;
  border: 1px solid var(--nx-warning-border);
  border-radius: var(--nx-radius-md);
  background: var(--nx-warning-soft);
  color: var(--nx-warning-strong);
  font-size: var(--nx-font-small);
  line-height: 1.5;
}
.routes-dirty-dot {
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--nx-warning);
}
.routes-dirty-text b {
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
.routes-dirty-bar .hint {
  color: var(--nx-warning-strong);
  opacity: 0.85;
}
.tag-link {
  display: inline-flex;
  padding: 0;
  border: 0;
  border-radius: var(--nx-radius-sm);
  background: none;
  font: inherit;
  line-height: 1;
  cursor: pointer;
  transition: opacity var(--nx-dur-fast) var(--nx-ease);
}
.tag-link:hover:not(:disabled) {
  opacity: 0.78;
}
.tag-link:disabled {
  cursor: default;
}
.tag-link:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: 1px;
}
.card-upstream-link,
.route-card-link {
  padding: 0;
  border: 0;
  background: none;
  font: inherit;
  cursor: pointer;
}
.card-upstream-link {
  color: var(--nx-text-2);
  text-decoration: underline;
  text-decoration-color: var(--nx-border-strong);
  text-underline-offset: 2px;
}
.card-upstream-link:hover:not(:disabled),
.route-card-link:hover {
  color: var(--nx-accent);
  text-decoration-color: currentColor;
}
.card-upstream-link:disabled {
  cursor: default;
  text-decoration: none;
}
.route-card-link {
  text-decoration: underline;
  text-decoration-color: var(--nx-border-strong);
  text-underline-offset: 2px;
}
.card-upstream-link:focus-visible,
.route-card-link:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: 2px;
}
.route-card-upstreams {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px 10px;
  margin-top: 6px;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
}

@media (max-width: 839px) {
  /* 手机触控：可点目标 ≥ 40px（--nx-touch） */
  .routes-help-btn {
    width: var(--nx-touch);
    height: var(--nx-touch);
  }
  .tag-link {
    align-items: center;
    min-height: var(--nx-touch);
  }
  .card-upstream-link,
  .route-card-link {
    display: inline-flex;
    align-items: center;
    min-height: var(--nx-touch);
  }
  /* 手机：卡片头里视图切换与计数同排，搜索独占一行，筛选与展示方式同排 */
  .routes-card-head {
    align-items: stretch;
  }
  .routes-card-tools {
    width: 100%;
  }
  .routes-card-tools .search-input {
    flex: 1 1 140px;
    width: auto;
    min-width: 0;
  }
  .routes-card-tools .status-filter {
    flex: 1 1 110px;
    width: auto;
    min-width: 0;
  }
  .routes-dirty-bar .el-button {
    flex: 1 1 0;
    margin-left: 0;
  }
  .routes-head-actions .routes-summary {
    width: 100%;
  }
}

@media (min-width: 1100px) {
  .route-cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(410px, 1fr));
    align-items: start;
  }
}

.route-form {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
/* 全局 .nx-form-* 已提供分区套件；这里只保留路由表单的少量布局差异 */
.route-form .nx-form-nav {
  margin: 0;
}
.route-form .nx-form-nav :deep(.el-button) {
  border: 1px solid transparent;
  background: transparent;
  color: var(--nx-text-2);
}
.route-form .nx-form-nav :deep(.el-button:hover) {
  border-color: var(--nx-border-subtle);
  background: var(--nx-surface);
  color: var(--nx-text);
}
.route-form :deep(.el-form-item) {
  margin-bottom: 14px;
}
.route-form :deep(.el-form-item__label) {
  padding-bottom: 6px;
  color: var(--nx-text-2);
  font-size: var(--nx-font-caption);
  line-height: 1.4;
}
.route-form :deep(.el-form-item__content) {
  flex-wrap: wrap;
}
</style>
