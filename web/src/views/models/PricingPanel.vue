<template>
  <div class="section-body" v-loading="pageLoading && !firstLoad">
    <div class="page-head pricing-page-head">
      <p class="page-desc pricing-desc">{{ pricingDesc }}</p>
    </div>

    <ContextBar :items="contextItems" @clear="clearContext">
      <el-button
        v-if="contextModel || contextUpstreamId"
        link
        type="primary"
        :icon="Operation"
        @click="gotoRoutesForContext"
      >
        查看模型路由
      </el-button>
    </ContextBar>

    <!-- 手机：3 个主 Tab + 更多，避免 5 个页签横向溢出 -->
    <!-- 自定义 Tab 为一组切换按钮：下拉触发器不是 tab，避免 role="tab" + menu 语义混用 -->
    <div v-if="isNarrow" class="mobile-tabs" role="group" aria-label="价格管理页签">
      <button
        v-for="t in MOBILE_TABS"
        :key="t.name"
        type="button"
        class="mobile-tab"
        :class="{ 'is-active': activeTab === t.name }"
        :aria-pressed="activeTab === t.name"
        @click="selectTab(t.name)"
      >
        {{ t.label }}
      </button>
      <el-dropdown trigger="click" class="mobile-tab-more" @command="selectTab">
        <button
          type="button"
          class="mobile-tab mobile-tab-more-btn"
          :class="{ 'is-active': isMoreTabActive }"
          :aria-label="`${moreTabLabel}：展开导入导出与汇率`"
          aria-haspopup="menu"
          :aria-current="isMoreTabActive ? 'true' : undefined"
        >
          {{ moreTabLabel }}
          <el-icon><ArrowDown /></el-icon>
        </button>
        <template #dropdown>
          <el-dropdown-menu>
            <el-dropdown-item command="import">导入 / 导出</el-dropdown-item>
            <el-dropdown-item command="fx">汇率</el-dropdown-item>
          </el-dropdown-menu>
        </template>
      </el-dropdown>
    </div>

    <!-- 页签本身不做卡片容器：内容区各卡自带边框，避免卡片套卡片 -->
    <el-tabs
      v-model="activeTab"
      class="page-tabs"
      @tab-change="onTabChange"
      @tab-click="onUserTabClick"
    >
      <!-- ===== Tab1 价格规则 ===== -->
      <el-tab-pane label="价格规则" name="rules">
        <div class="toolbar pricing-toolbar">
          <el-select
            v-model="filterUpstream"
            class="filter-select"
            filterable
            clearable
            placeholder="按上游筛选"
            aria-label="按上游筛选价格规则"
            @change="loadRules"
          >
            <el-option v-for="u in upstreams" :key="u.id" :value="u.id" :label="u.name" />
          </el-select>
          <el-input
            v-model="filterModel"
            class="filter-select"
            :placeholder="isNarrow ? '搜索模型名' : '按模型名筛选'"
            aria-label="搜索模型名"
            clearable
          />
          <el-button :icon="Refresh" class="tool-icon" title="刷新" aria-label="刷新" @click="loadRules">
            {{ isNarrow ? '' : '刷新' }}
          </el-button>
          <el-button v-if="!isNarrow" :icon="RefreshLeft" @click="resetFilter">重置</el-button>
          <ListViewToggle v-model="listView" />
          <div class="spacer" />
          <el-button type="primary" class="primary-action" :icon="Plus" @click="openModelPrice()">
            按模型定价
          </el-button>
          <el-tooltip
            v-if="!isNarrow"
            content="按单条规则配置图片、视频、有效期等高级项"
            placement="top"
          >
            <el-button class="advanced-rule-btn" :icon="Setting" @click="openCreate">高级规则</el-button>
          </el-tooltip>
          <el-dropdown v-if="isNarrow" class="mobile-more-actions" trigger="click" @command="onMobileMore">
            <el-button :icon="MoreFilled" aria-label="更多操作" />
            <template #dropdown>
              <el-dropdown-menu>
                <el-dropdown-item command="reset" :icon="RefreshLeft">重置筛选</el-dropdown-item>
                <el-dropdown-item command="advanced" :icon="Setting" divided>高级规则</el-dropdown-item>
              </el-dropdown-menu>
            </template>
          </el-dropdown>
        </div>

        <el-card shadow="never" class="section-card">
          <div v-if="firstLoad" class="price-skeleton" aria-busy="true" aria-label="价格规则加载中">
            <div v-for="i in 5" :key="i" class="price-skeleton-row">
              <div class="price-skeleton-lines">
                <SkeletonBlock width="42%" height="15" />
                <SkeletonBlock width="28%" height="12" />
              </div>
              <SkeletonBlock width="18%" height="12" />
              <SkeletonBlock width="64px" height="24" radius="8px" />
            </div>
          </div>
          <ErrorState v-else-if="rulesError" title="价格规则加载失败" :message="rulesError" @retry="loadRules" />
          <template v-else>
          <!-- 卡片视图：按模型聚合，展开后可逐条查看/操作规则 -->
          <div v-if="showCards" v-loading="rulesLoading" class="price-cards nx-list-cards">
            <EmptyState v-if="!pageGroups.length" :title="rulesEmptyText" :description="rulesEmptyDesc">
              <template #actions>
                <el-button type="primary" :icon="Plus" @click="openModelPrice()">按模型定价</el-button>
                <el-button :icon="Setting" @click="openCreate">高级规则</el-button>
              </template>
            </EmptyState>

            <article v-for="row in pageGroups" :key="row.key" class="price-card nx-list-card">
              <div class="price-card-head">
                <CopyText :text="row.model_id" :truncate="28" />
                <button
                  v-if="row.upstream_name"
                  type="button"
                  class="price-card-upstream price-card-upstream-btn"
                  :title="`查看上游配置：${row.upstream_name}`"
                  @click="gotoUpstream(row.upstream_id)"
                >
                  {{ row.upstream_name }}
                </button>
              </div>
              <div class="price-card-prices">
                <template v-for="u in TOKEN_UNITS" :key="u">
                  <span v-if="row.unitMap[u]" class="price-line">
                    {{ UNIT_SHORT[u] }} {{ fmtMoney(row.unitMap[u].base_price) }}
                    {{ row.unitMap[u].currency }}/1M
                    <el-tag v-if="row.unitMap[u].segments?.length" size="small" effect="plain">
                      {{ row.unitMap[u].segments.length }}段
                    </el-tag>
                    <el-tag v-if="!row.unitMap[u].enabled" size="small" type="info" effect="plain">已停用</el-tag>
                  </span>
                </template>
                <span v-if="row.otherCount" class="price-line">其他 {{ row.otherCount }} 条</span>
              </div>

              <el-collapse class="price-rules">
                <el-collapse-item :title="`全部 ${row.rules.length} 条规则`" :name="row.key">
                  <div v-for="r in row.rules" :key="r.id" class="price-rule">
                    <div class="price-rule-head">
                      <span>{{ UNIT_LABEL(r.unit) }}</span>
                      <span class="mono">{{ fmtMoney(r.base_price) }} {{ r.currency }}</span>
                      <span class="spacer" />
                      <el-switch
                        v-model="r.enabled"
                        size="small"
                        :loading="togglingSet.has(r.id)"
                        :aria-label="`启用规则 ${r.model_id} ${UNIT_LABEL(r.unit)}`"
                        @change="(val: boolean) => toggleEnabled(r, val)"
                      />
                    </div>
                    <div
                      v-if="r.segments?.length || r.dimension_key || r.effective_from || r.effective_to"
                      class="price-rule-meta"
                    >
                      <span v-if="r.segments?.length">{{ r.segments.length }} 段</span>
                      <span v-if="r.dimension_key">{{ r.dimension_key }}</span>
                      <span v-if="r.effective_from || r.effective_to">{{ effectiveRange(r) }}</span>
                    </div>
                    <div class="price-rule-foot">
                      <el-button size="small" link type="primary" @click="openEdit(r)">高级编辑</el-button>
                      <el-button
                        size="small"
                        link
                        type="danger"
                        :loading="deletingSet.has(r.id)"
                        @click="removeRule(r)"
                      >
                        删除
                      </el-button>
                    </div>
                  </div>
                </el-collapse-item>
              </el-collapse>

              <div class="price-card-foot">
                <el-button
                  link
                  type="primary"
                  :title="`查看模型 ${row.model_id} 的路由配置`"
                  :aria-label="`查看模型 ${row.model_id} 的路由配置`"
                  @click="gotoRoutesForModel(row.model_id)"
                >
                  查看路由
                </el-button>
                <span class="spacer" />
                <el-button size="small" type="primary" plain @click="openModelPrice(row)">
                  编辑定价
                </el-button>
              </div>
            </article>
          </div>

          <el-table v-else :data="pageGroups" v-loading="rulesLoading" row-key="key" size="small">
            <template #empty>
              <EmptyState :title="rulesEmptyText" :description="rulesEmptyDesc">
                <template #actions>
                  <el-button type="primary" :icon="Plus" @click="openModelPrice()">按模型定价</el-button>
                  <el-button :icon="Setting" @click="openCreate">高级规则</el-button>
                </template>
              </EmptyState>
            </template>
            <el-table-column type="expand">
              <template #default="{ row }">
                <div class="rule-expand">
                  <el-table :data="row.rules" size="small">
                    <el-table-column label="计价单位" :min-width="isNarrow ? 90 : 150">
                      <template #default="{ row: r }">
                        {{ UNIT_LABEL(r.unit) }}
                        <template v-if="isNarrow && !r.enabled">
                          <br />
                          <el-tag size="small" type="info" effect="plain" class="sub-line">
                            已停用
                          </el-tag>
                        </template>
                      </template>
                    </el-table-column>
                    <el-table-column v-if="!isNarrow" label="币种" width="70" align="center">
                      <template #default="{ row: r }">{{ r.currency }}</template>
                    </el-table-column>
                    <el-table-column label="基础单价" :min-width="isNarrow ? 84 : 110" align="right">
                      <template #default="{ row: r }"><span class="mono">{{ fmtMoney(r.base_price) }}</span></template>
                    </el-table-column>
                    <el-table-column v-if="!isNarrow" label="分段" width="90" align="center">
                      <template #default="{ row: r }">
                        <el-tooltip v-if="r.segments && r.segments.length" placement="top">
                          <template #content>
                            <div v-for="(s, i) in r.segments" :key="i" class="seg-tip">{{ segTitle(s) }}</div>
                          </template>
                          <el-tag size="small" type="primary" effect="plain">{{ r.segments.length }} 段</el-tag>
                        </el-tooltip>
                        <span v-else class="hint">—</span>
                      </template>
                    </el-table-column>
                    <el-table-column v-if="!isNarrow" label="维度" min-width="120">
                      <template #default="{ row: r }">
                        <el-tooltip v-if="r.dimensions && Object.keys(r.dimensions).length" placement="top">
                          <template #content>
                            <div v-for="(v, k) in r.dimensions" :key="k" class="seg-tip">{{ k }} = {{ fmtDimensionValue(v) }}</div>
                          </template>
                          <span class="mono">{{ r.dimension_key || '维度' }}</span>
                        </el-tooltip>
                        <span v-else class="hint">—</span>
                      </template>
                    </el-table-column>
                    <el-table-column v-if="!isNarrow" label="启用" width="70" align="center">
                      <template #default="{ row: r }">
                        <el-switch
                          v-model="r.enabled"
                          size="small"
                          :loading="togglingSet.has(r.id)"
                          :aria-label="`启用规则 ${r.model_id} ${UNIT_LABEL(r.unit)}`"
                          @change="(val: boolean) => toggleEnabled(r, val)"
                        />
                      </template>
                    </el-table-column>
                    <el-table-column v-if="!isNarrow" label="有效期" min-width="200">
                      <template #default="{ row: r }">{{ effectiveRange(r) }}</template>
                    </el-table-column>
                    <el-table-column
                      label="操作"
                      :width="isNarrow ? 80 : 150"
                      :fixed="isNarrow ? false : 'right'"
                    >
                      <template #default="{ row: r }">
                        <el-dropdown
                          v-if="isNarrow"
                          trigger="click"
                          @command="(c: string) => onRuleAction(c, r)"
                        >
                          <el-button
                            size="small"
                            :aria-label="`规则操作 ${r.model_id} ${UNIT_LABEL(r.unit)}`"
                          >
                            操作<el-icon class="el-icon--right"><ArrowDown /></el-icon>
                          </el-button>
                          <template #dropdown>
                            <el-dropdown-menu>
                              <el-dropdown-item command="edit">高级编辑</el-dropdown-item>
                              <el-dropdown-item command="toggle">
                                {{ r.enabled ? '停用' : '启用' }}
                              </el-dropdown-item>
                              <el-dropdown-item
                                command="delete"
                                divided
                                :disabled="deletingSet.has(r.id)"
                              >
                                {{ deletingSet.has(r.id) ? '删除中…' : '删除' }}
                              </el-dropdown-item>
                            </el-dropdown-menu>
                          </template>
                        </el-dropdown>
                        <template v-else>
                          <el-button size="small" @click="openEdit(r)">高级编辑</el-button>
                          <el-button
                            size="small"
                            type="danger"
                            :loading="deletingSet.has(r.id)"
                            @click="removeRule(r)"
                          >
                            删除
                          </el-button>
                        </template>
                      </template>
                    </el-table-column>
                  </el-table>
                </div>
              </template>
            </el-table-column>
            <el-table-column label="模型" :min-width="isNarrow ? 120 : isCompact ? 140 : isTablet ? 190 : isDense ? 200 : 220">
              <template #default="{ row }">
                <CopyText :text="row.model_id" :truncate="28" />
                <!-- 窄屏：把各计价单位单价折到模型名下方（否则单位列全被隐藏后价格无处可看） -->
                <div v-if="isNarrow" class="sub-line">
                  <template v-for="u in TOKEN_UNITS" :key="u">
                    <span v-if="row.unitMap[u]" class="price-line">
                      {{ UNIT_SHORT[u] }} {{ fmtMoney(row.unitMap[u].base_price) }}
                      {{ row.unitMap[u].currency }}/1M
                    </span>
                  </template>
                  <span v-if="row.otherCount" class="price-line">其他 {{ row.otherCount }} 条</span>
                </div>
              </template>
            </el-table-column>
            <el-table-column v-if="!isNarrow && !isTablet" label="上游" min-width="120" show-overflow-tooltip>
              <template #default="{ row }">
                <el-button
                  v-if="row.upstream_id"
                  link
                  type="primary"
                  class="cell-link-btn"
                  :title="`查看上游配置：${row.upstream_name || ''}`"
                  @click="gotoUpstream(row.upstream_id)"
                >
                  {{ row.upstream_name || '-' }}
                </el-button>
                <span v-else>-</span>
              </template>
            </el-table-column>
            <template v-if="!isNarrow">
              <template v-for="u in TOKEN_UNITS" :key="u">
              <el-table-column
                v-if="
                  (!isTablet || u !== 'token_cache_write') &&
                  (!isCompact || u === 'token_in' || u === 'token_out')
                "
                :min-width="isCompact ? 94 : isTablet ? 96 : 100"
                align="right"
              >
              <template #header>
                <el-tooltip :content="UNIT_LABEL(u)" placement="top">
                  <span>{{ UNIT_SHORT[u] }} /1M</span>
                </el-tooltip>
              </template>
              <template #default="{ row }">
                <template v-if="row.unitMap[u]">
                  <span class="mono">{{ fmtMoney(row.unitMap[u].base_price) }}</span>
                  <span class="hint currency">{{ row.unitMap[u].currency }}</span>
                  <el-tag
                    v-if="row.unitMap[u].segments?.length"
                    size="small"
                    effect="plain"
                    class="ml-1"
                  >
                    {{ row.unitMap[u].segments.length }}段
                  </el-tag>
                  <el-tag
                    v-if="!row.unitMap[u].enabled"
                    size="small"
                    type="info"
                    effect="plain"
                    class="ml-1"
                  >
                    已停用
                  </el-tag>
                </template>
                <span v-else class="hint">—</span>
              </template>
            </el-table-column>
              </template>
            </template>
            <el-table-column v-if="!isNarrow && !isTablet" label="其他" width="90" align="center">
              <template #default="{ row }">
                <el-tag v-if="row.otherCount" size="small" type="info" effect="plain">{{ row.otherCount }} 条</el-tag>
                <span v-else class="hint">—</span>
              </template>
            </el-table-column>
            <el-table-column
              label="操作"
              :width="isNarrow ? 72 : isCompact ? 76 : isTablet ? 110 : isDense ? 150 : 190"
              :fixed="isNarrow ? false : 'right'"
            >
              <template #default="{ row }">
                <el-dropdown
                  v-if="isNarrow || isTablet"
                  trigger="click"
                  @command="(c: string) => onModelAction(c, row)"
                >
                  <el-button size="small">
                    操作<el-icon class="el-icon--right"><ArrowDown /></el-icon>
                  </el-button>
                  <template #dropdown>
                    <el-dropdown-menu>
                      <el-dropdown-item command="edit">编辑定价</el-dropdown-item>
                      <el-dropdown-item command="routes">查看模型路由</el-dropdown-item>
                    </el-dropdown-menu>
                  </template>
                </el-dropdown>
                <template v-else>
                  <el-button link type="primary" @click="openModelPrice(row)">编辑定价</el-button>
                  <el-button
                    link
                    type="primary"
                    :title="`查看模型 ${row.model_id} 的路由配置`"
                    :aria-label="`查看模型 ${row.model_id} 的路由配置`"
                    @click="gotoRoutesForModel(row.model_id)"
                  >
                    路由
                  </el-button>
                </template>
              </template>
            </el-table-column>
          </el-table>
          <div v-if="!showCards && isTablet && !isNarrow" class="hint table-note">
            屏幕较窄，已收起部分次要列；展开行可查看全部规则，不影响编辑定价。
          </div>
          <TablePager
            v-if="filteredGroups.length"
            v-model:page="page"
            v-model:size="pageSize"
            :total="filteredGroups.length"
            :page-sizes="[10, 20, 50]"
          />
          </template>
        </el-card>
      </el-tab-pane>

      <!-- ===== Tab2 未定价模型 ===== -->
      <el-tab-pane label="未定价模型" name="unpriced" lazy>
        <el-alert
          type="info"
          :closable="false"
          show-icon
          title="未设置价格的模型仍可调用，但成本会显示为空，也不计入成本统计。"
          class="mb-4"
        />
        <div class="toolbar pricing-toolbar">
          <el-input
            v-model="unpricedKeyword"
            class="filter-select"
            placeholder="搜索模型 / 上游"
            clearable
            :prefix-icon="Search"
            aria-label="搜索未定价模型"
          />
          <el-select
            v-model="unpricedUpstream"
            class="filter-select"
            filterable
            clearable
            placeholder="全部上游"
            aria-label="上游"
          >
            <el-option v-for="u in upstreams" :key="u.id" :value="u.id" :label="u.name" />
          </el-select>
          <ListViewToggle v-model="unpricedListView" />
          <div class="spacer" />
          <el-button
            class="tool-icon"
            :icon="Refresh"
            :loading="unpricedLoading"
            title="刷新"
            aria-label="刷新"
            @click="loadUnpriced"
          >
            {{ isNarrow ? '' : '刷新' }}
          </el-button>
        </div>
        <el-card shadow="never" class="section-card">
          <div v-loading="unpricedLoading" class="unpriced-body">
            <EmptyState
              v-if="!unpricedLoading && !filteredUnpriced.length"
              :title="unpricedEmptyTitle"
              :description="unpricedEmptyDesc"
            >
              <template #actions>
                <el-button v-if="hasUnpricedFilter" @click="clearUnpricedFilters">清空筛选</el-button>
              </template>
            </EmptyState>
            <div v-else-if="showUnpricedCards" class="unpriced-cards">
              <article
                v-for="row in pagedUnpriced"
                :key="`${row.upstream_id}:${row.model_id}`"
                class="unpriced-card nx-list-card"
              >
                <div class="unpriced-card-head">
                  <CopyText :text="row.model_id" :truncate="28" />
                </div>
                <div class="unpriced-card-meta">
                  <button
                    v-if="row.upstream_id"
                    type="button"
                    class="unpriced-meta-link"
                    :title="`查看上游配置：${row.upstream_name}`"
                    @click="gotoUpstream(row.upstream_id)"
                  >
                    {{ row.upstream_name }}
                  </button>
                  <span v-else>{{ row.upstream_name }}</span>
                </div>
                <div class="unpriced-card-foot">
                  <el-button size="small" type="primary" :icon="PriceTag" @click="priceUpstream(row)">
                    为此模型定价
                  </el-button>
                  <el-button size="small" :icon="View" @click="viewModelRules(row)">
                    查看已有规则
                  </el-button>
                </div>
              </article>
            </div>
            <el-table v-else :data="pagedUnpriced" size="small" empty-text="暂无未定价模型">
              <el-table-column label="上游" :min-width="isNarrow ? 100 : 180" show-overflow-tooltip>
                <template #default="{ row }">
                  <el-button
                    v-if="row.upstream_id"
                    link
                    type="primary"
                    class="cell-link-btn"
                    :title="`查看上游配置：${row.upstream_name}`"
                    @click="gotoUpstream(row.upstream_id)"
                  >
                    {{ row.upstream_name }}
                  </el-button>
                  <span v-else>{{ row.upstream_name }}</span>
                </template>
              </el-table-column>
              <el-table-column label="模型" :min-width="isNarrow ? 130 : 200" show-overflow-tooltip>
                <template #default="{ row }">
                  <CopyText :text="row.model_id" :truncate="isNarrow ? 20 : 28" />
                </template>
              </el-table-column>
              <el-table-column
                label="操作"
                :width="isNarrow ? 76 : 300"
                :align="isNarrow ? 'center' : 'left'"
              >
                <template #default="{ row }">
                  <el-dropdown
                    v-if="isNarrow"
                    trigger="click"
                    @command="(c: string) => onUnpricedAction(c, row)"
                  >
                    <el-button size="small" :aria-label="`未定价模型操作 ${row.model_id}`">
                      操作<el-icon class="el-icon--right"><ArrowDown /></el-icon>
                    </el-button>
                    <template #dropdown>
                      <el-dropdown-menu>
                        <el-dropdown-item command="price">为此模型定价</el-dropdown-item>
                        <el-dropdown-item command="rules">查看该模型已有规则</el-dropdown-item>
                      </el-dropdown-menu>
                    </template>
                  </el-dropdown>
                  <template v-else>
                    <el-button size="small" type="primary" :icon="PriceTag" @click="priceUpstream(row)">
                      为此模型定价
                    </el-button>
                    <el-button size="small" :icon="View" @click="viewModelRules(row)">
                      查看该模型已有规则
                    </el-button>
                  </template>
                </template>
              </el-table-column>
            </el-table>
          </div>
          <TablePager
            v-if="filteredUnpriced.length"
            v-model:page="unpricedPage"
            v-model:size="unpricedPageSize"
            :total="filteredUnpriced.length"
            :page-sizes="[10, 20, 50]"
          />
        </el-card>
      </el-tab-pane>

      <!-- ===== Tab3 价格试算 ===== -->
      <el-tab-pane label="价格试算" name="preview" lazy>
        <div class="preview-layout">
        <el-card shadow="never" class="preview-form-card">
          <el-form
            ref="previewFormRef"
            :model="previewForm"
            :rules="previewRules"
            :label-position="isNarrow ? 'top' : 'right'"
            label-width="150px"
            @submit.prevent
            @keyup.enter="onPreviewEnter"
          >
            <el-form-item label="上游" prop="upstream_id">
              <el-select class="w-300" v-model="previewForm.upstream_id" filterable placeholder="请选择上游">
                <el-option v-for="u in upstreams" :key="u.id" :value="u.id" :label="u.name" />
              </el-select>
            </el-form-item>
            <el-form-item label="模型 ID" prop="model_id">
              <el-input class="w-300" v-model="previewForm.model_id" placeholder="如 gpt-4o" clearable />
            </el-form-item>
            <el-form-item label="计费时间">
              <el-date-picker
                class="w-300"
                v-model="previewForm.at"
                type="datetime"
                value-format="YYYY-MM-DD HH:mm:ss"
                placeholder="（可选）默认当前时间"
                clearable
                />
              <span class="hint ml-2">留空 = 当前时间</span>
            </el-form-item>

            <div class="form-subhead">本次用量（可不填）</div>
            <el-form-item label="输入 tokens">
              <el-input-number class="w-200" v-model="previewForm.prompt_tokens" :min="0" :controls="false" />
            </el-form-item>
            <el-form-item label="输出 tokens">
              <el-input-number class="w-200" v-model="previewForm.completion_tokens" :min="0" :controls="false" />
            </el-form-item>
            <el-form-item label="缓存写 tokens">
              <el-input-number class="w-200" v-model="previewForm.cache_write_tokens" :min="0" :controls="false" />
            </el-form-item>
            <el-form-item label="缓存读 tokens">
              <el-input-number class="w-200" v-model="previewForm.cache_read_tokens" :min="0" :controls="false" />
            </el-form-item>
            <el-form-item label="图片数量">
              <el-input-number class="w-200" v-model="previewForm.images" :min="0" :controls="false" />
            </el-form-item>

            <el-collapse v-model="mediaOpen" class="preview-advanced">
              <el-collapse-item name="media" title="媒体参数（图片 / 视频，可选）">
                <el-form-item label="图片尺寸">
                  <el-input class="w-300" v-model="previewForm.image_size" placeholder="如 1024x1024" clearable />
                </el-form-item>
                <el-form-item label="视频秒数">
                  <el-input-number class="w-300" v-model="previewForm.video_seconds" :min="0" :max="86400" :precision="3"
                    :controls="false" placeholder="如 10（支持小数）" />
                </el-form-item>
                <el-form-item label="视频分辨率">
                  <el-input class="w-300" v-model="previewForm.video_resolution" placeholder="如 1080p" clearable />
                </el-form-item>
                <el-form-item label="视频任务类型">
                  <el-input class="w-300" v-model="previewForm.video_task_type" placeholder="如 text2video" clearable />
                </el-form-item>
              </el-collapse-item>
            </el-collapse>

            <el-form-item>
              <el-button type="primary" :icon="Search" :loading="previewing" @click="runPreview">试算</el-button>
              <el-button :icon="RefreshLeft" @click="resetPreview">清空</el-button>
            </el-form-item>
          </el-form>
        </el-card>

        <el-card shadow="never" class="section-card">
          <template #header>
            <div class="card-title"><span>试算结果</span></div>
          </template>
          <el-alert
            v-if="previewStale"
            type="warning"
            :closable="false"
            show-icon
            title="参数已变更，结果未刷新"
            description="下方展示的是上一次试算结果，请修改参数后重新试算。"
            class="mb-4"
          />
          <PreviewPanel :resp="previewResp" />
        </el-card>
        </div>
      </el-tab-pane>

      <!-- ===== Tab4 导入/导出 ===== -->
      <el-tab-pane label="导入 / 导出" name="import" lazy>
        <el-card shadow="never" class="section-card">
          <template #header>
            <div class="card-title"><span>导出价格</span></div>
          </template>
          <div class="hint mb-3">
            导出全部价格规则，可用于备份或迁移到其他实例。XML 为缩进格式，便于阅读；JSON 适合程序处理。
          </div>
          <div class="export-row">
            <el-radio-group v-model="exportFormat">
              <el-radio-button value="xml">XML</el-radio-button>
              <el-radio-button value="json">JSON</el-radio-button>
            </el-radio-group>
            <el-button type="primary" :icon="Download" :loading="exporting" @click="doExport">
              导出
            </el-button>
            <span class="hint">文件名 nextapi-prices.{{ exportFormat }}</span>
          </div>
        </el-card>

        <ImportPanel @saved="onImportSaved" />
      </el-tab-pane>

      <!-- ===== Tab5 汇率 ===== -->
      <el-tab-pane label="汇率" name="fx" lazy>
        <FxPanel />
      </el-tab-pane>
    </el-tabs>

    <!-- 规则新建/编辑弹窗 -->
    <RuleFormDialog ref="formDialogRef" :upstreams="upstreams" @saved="onRuleSaved" />
    <!-- 按模型定价弹窗 -->
    <ModelPriceDialog ref="modelDialogRef" :upstreams="upstreams" @saved="onRuleSaved" />
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ElMessage, type FormInstance, type FormRules } from 'element-plus'
import {
  ArrowDown,
  Download,
  MoreFilled,
  Operation,
  Plus,
  PriceTag,
  Refresh,
  RefreshLeft,
  Search,
  Setting,
  View,
} from '@element-plus/icons-vue'
import dayjs from 'dayjs'
import { pricingApi, upstreamApi } from '@/api'
import { errMsg } from '@/api/http'
import { UNIT_LABEL, UNIT_SHORT } from '@/utils/consts'
import { fmtMoney } from '@/utils/format'
import { downloadText } from '@/utils/download'
import { confirmDanger } from '@/utils/confirm'
import ContextBar, { type ContextBarItem } from '@/components/common/ContextBar.vue'
import CopyText from '@/components/common/CopyText.vue'
import TablePager from '@/components/common/TablePager.vue'
import SkeletonBlock from '@/components/common/SkeletonBlock.vue'
import ErrorState from '@/components/common/ErrorState.vue'
import EmptyState from '@/components/common/EmptyState.vue'
import ListViewToggle from '@/components/common/ListViewToggle.vue'
import type {
  PreviewReq,
  PreviewResp,
  PriceExportFormat,
  PriceSegment,
  PriceUnit,
  RuleItem,
  UnpricedItem,
  UpstreamOut,
} from '@/api/types'
import { fmtDimensionValue } from '@/components/pricing/types'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { useListView } from '@/composables/useListView'
import { useModelBadges } from '@/composables/useModelBadges'
import RuleFormDialog from '@/components/pricing/RuleFormDialog.vue'
import ModelPriceDialog from '@/components/pricing/ModelPriceDialog.vue'
import PreviewPanel from '@/components/pricing/PreviewPanel.vue'
import ImportPanel from '@/components/pricing/ImportPanel.vue'
import FxPanel from '@/components/pricing/FxPanel.vue'
import { MODEL_TAB_COPY } from './modelCopy'

const upstreams = ref<UpstreamOut[]>([])
const pageLoading = ref(false)
const route = useRoute()
const router = useRouter()

// —— 跨子页联动上下文：模型 / 上游（可带 edit=1 直接打开按模型定价）——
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
/** 由上下文带入的筛选值：用户手动改写筛选时同步清理 URL 上下文 */
let appliedModelContext = ''
let appliedUpstreamContext = ''
/** 已应用的 URL sub 页签，避免无关 query 变化把用户手动切换的页签拽回去 */
let appliedSub = ''
/** 带入到未定价 / 价格试算页签的上下文值，清除上下文时一并回收 */
let appliedUnpricedKeyword = ''
let appliedUnpricedUpstream = ''
let appliedPreviewModel = ''
let appliedPreviewUpstream = ''

/** 窄屏卡片；平板/密集宽度隐藏次要列，操作列收成下拉菜单 */
const { isMobile: isNarrow, isCompact, isTablet, isDense } = useBreakpoint()
const { viewMode: listView, isCard: showCards } = useListView('pricing')

/** 窄屏模型聚合行操作分发 */
function onModelAction(command: string, row: ModelGroup) {
  if (command === 'edit') openModelPrice(row)
  else if (command === 'routes') gotoRoutesForModel(row.model_id)
}

/** 窄屏规则行操作分发（含启用切换，避免窄屏丢失该功能） */
function onRuleAction(command: string, row: RuleItem) {
  if (command === 'edit') openEdit(row)
  else if (command === 'delete') void removeRule(row)
  else if (command === 'toggle') void toggleEnabled(row, !row.enabled)
}

const activeTab = ref('rules')
const pricingDesc = MODEL_TAB_COPY.pricing.pageDesc
const MOBILE_TABS = [
  { name: 'rules', label: '价格规则' },
  { name: 'unpriced', label: '未定价模型' },
  { name: 'preview', label: '价格试算' },
] as const
const isMoreTabActive = computed(() => activeTab.value === 'import' || activeTab.value === 'fx')
const moreTabLabel = computed(() => {
  if (activeTab.value === 'import') return '导入导出'
  if (activeTab.value === 'fx') return '汇率'
  return '更多'
})

/** 手机自定义页签：与 el-tabs 共用 activeTab，并补齐懒加载触发 */
function selectTab(name: string) {
  activeTab.value = name
  onTabChange(name)
  // 用户手动切页签后不再保留 URL 中的 sub，避免后续筛选变化被拉回旧页签
  removeQueryKeys(['sub'])
}

/** 桌面 el-tabs 用户点击页签（tab-click 只在用户点击时触发） */
function onUserTabClick() {
  removeQueryKeys(['sub'])
}

/** 手机筛选区「更多」：高级规则入口 */
function onMobileMore(command: string) {
  if (command === 'advanced') openCreate()
  else if (command === 'reset') resetFilter()
}

const formDialogRef = ref<InstanceType<typeof RuleFormDialog>>()
const modelDialogRef = ref<InstanceType<typeof ModelPriceDialog>>()

async function loadUpstreams() {
  try {
    upstreams.value = await upstreamApi.list()
  } catch (e) {
    ElMessage.error(errMsg(e))
  }
}

// —— Tab1 价格规则 ——
const rules = ref<RuleItem[]>([])
const rulesLoading = ref(false)
/** 规则列表加载失败信息（非空时表格空态改为失败提示 + 重试） */
const rulesError = ref('')
/** 首屏骨架：首次加载且尚无规则数据时使用，刷新已有数据仍走蒙层 */
const firstLoad = computed(() => pageLoading.value && rules.value.length === 0 && !rulesError.value)
const filterUpstream = ref('')
// 模型名过滤词：客户端过滤（见 filteredGroups），并驱动「未定价 → 查看已有规则」跳转。
const filterModel = ref('')
// 客户端分页状态
const page = ref(1)
const pageSize = ref(20)
const togglingSet = reactive(new Set<string>())
const deletingSet = reactive(new Set<string>())

// 请求序号：防筛选并发时旧响应覆盖
let rulesSeq = 0

async function loadRules() {
  const seq = ++rulesSeq
  rulesLoading.value = true
  try {
    // 上游走服务端过滤；模型名搜索在本地完成，避免每次击键打后端。
    const resp = await pricingApi.list(filterUpstream.value || undefined)
    if (seq !== rulesSeq) return
    rules.value = resp
    rulesError.value = ''
  } catch (e) {
    if (seq !== rulesSeq) return
    rulesError.value = errMsg(e)
    ElMessage.error(errMsg(e))
  } finally {
    if (seq === rulesSeq) rulesLoading.value = false
  }
}

function resetFilter() {
  filterUpstream.value = ''
  filterModel.value = ''
  page.value = 1
  removeQueryKeys(['model', 'upstream'])
  loadRules()
}

/** 导入成功后同步刷新「价格规则」与「未定价模型」，避免页面继续显示旧数据 */
function onImportSaved() {
  loadRules()
  loadUnpriced()
}

function segTitle(s: PriceSegment): string {
  const name = s.name?.trim() ? s.name.trim() : '(未命名)'
  return `${name}: ${s.price}`
}

// 展示精确到分钟：同日多个时间段的有效期规则可区分
function fmtMinute(iso?: string | null): string {
  if (!iso) return '-'
  const d = dayjs(iso)
  return d.isValid() ? d.format('YYYY-MM-DD HH:mm') : '-'
}

function effectiveRange(row: RuleItem): string {
  return `${fmtMinute(row.effective_from)} ~ ${fmtMinute(row.effective_to)}`
}

// —— 按模型分组（默认视图）：同供应商+同模型的多条单位规则聚合为一行 ——
const TOKEN_UNITS: PriceUnit[] = ['token_in', 'token_out', 'token_cache_write', 'token_cache_read']

interface ModelGroup {
  key: string
  upstream_id: string
  model_id: string
  upstream_name: string | null
  unitMap: Partial<Record<PriceUnit, RuleItem>>
  otherCount: number
  rules: RuleItem[]
}

const modelGroups = computed<ModelGroup[]>(() => {
  const map = new Map<string, ModelGroup>()
  for (const r of rules.value) {
    const key = `${r.upstream_id}|${r.model_id}`
    let g = map.get(key)
    if (!g) {
      g = {
        key,
        upstream_id: r.upstream_id,
        model_id: r.model_id,
        upstream_name: r.upstream_name,
        unitMap: {},
        otherCount: 0,
        rules: [],
      }
      map.set(key, g)
    }
    g.rules.push(r)
    if (TOKEN_UNITS.includes(r.unit)) {
      // 同单位多条（如不同有效期）：取启用的第一条
      if (!g.unitMap[r.unit] || (r.enabled && !g.unitMap[r.unit]!.enabled)) g.unitMap[r.unit] = r
    } else {
      g.otherCount++
    }
  }
  return [...map.values()].sort((a, b) => a.model_id.localeCompare(b.model_id))
})

// 客户端搜索：按模型名关键词过滤聚合行（大小写不敏感）
const filteredGroups = computed<ModelGroup[]>(() => {
  const kw = filterModel.value.trim().toLowerCase()
  if (!kw) return modelGroups.value
  return modelGroups.value.filter((g) => g.model_id.toLowerCase().includes(kw))
})

// 搜索无匹配时的空态文案
const rulesEmptyText = computed(() => {
  const kw = filterModel.value.trim()
  if (modelGroups.value.length && kw && !filteredGroups.value.length) {
    return `未找到匹配「${kw}」的价格规则`
  }
  return '还没有价格规则'
})
const rulesEmptyDesc = computed(() =>
  modelGroups.value.length && filterModel.value.trim() && !filteredGroups.value.length
    ? '换个关键词，或清空筛选后再试。'
    : '为模型配置价格后，请求成本才会进入统计；未定价模型仍可调用，但成本显示为空。',
)

// 客户端分页（10/20/50，默认 20）；渲染时取安全页码，不在 computed 内改状态
const pageGroups = computed<ModelGroup[]>(() => {
  const total = filteredGroups.value.length
  const maxPage = Math.max(1, Math.ceil(total / pageSize.value))
  const current = Math.min(Math.max(page.value, 1), maxPage)
  const start = (current - 1) * pageSize.value
  return filteredGroups.value.slice(start, start + pageSize.value)
})

// 数据量变化时收敛页码；筛选/页大小变化回到首页，避免停留在空页
watch(
  () => filteredGroups.value.length,
  (total) => {
    const maxPage = Math.max(1, Math.ceil(total / pageSize.value))
    if (page.value > maxPage) page.value = maxPage
  },
)
watch(
  () => [filterUpstream.value, filterModel.value, pageSize.value] as const,
  () => {
    page.value = 1
  },
)

function openModelPrice(row?: ModelGroup) {
  if (row) {
    modelDialogRef.value?.open({ upstream_id: row.upstream_id, model_id: row.model_id })
    return
  }
  // 从路由联动过来时，把当前筛选中的模型 / 上游直接带入弹窗
  const prefill: { upstream_id?: string; model_id?: string } = {}
  if (filterUpstream.value) prefill.upstream_id = filterUpstream.value
  if (filterModel.value.trim()) prefill.model_id = filterModel.value.trim()
  modelDialogRef.value?.open(Object.keys(prefill).length ? prefill : undefined)
}

function openCreate() {
  formDialogRef.value?.open()
}

function openEdit(row: RuleItem) {
  formDialogRef.value?.open(row)
}

async function toggleEnabled(row: RuleItem, val: boolean) {
  togglingSet.add(row.id)
  try {
    const updated = await pricingApi.update(row.id, { enabled: val })
    Object.assign(row, updated)
    ElMessage.success(val ? '已启用' : '已禁用')
  } catch (e) {
    row.enabled = !val
    ElMessage.error(errMsg(e))
  } finally {
    togglingSet.delete(row.id)
  }
}

async function removeRule(row: RuleItem) {
  if (deletingSet.has(row.id)) return
  const ok = await confirmDanger({
    title: '删除价格规则',
    message: `将删除「${row.model_id}」在「${row.upstream_name || '该上游'}」的价格规则。删除后该组合不再计价（成本记为 NULL），历史已产生成本不受影响。`,
  })
  if (!ok) return
  deletingSet.add(row.id)
  try {
    await pricingApi.remove(row.id)
    ElMessage.success('已删除')
    loadRules()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    deletingSet.delete(row.id)
  }
}

function onRuleSaved() {
  loadRules()
  // 未定价列表可能已被定价
  loadUnpriced()
}

// —— Tab2 未定价模型 ——
const unpricedItems = ref<UnpricedItem[]>([])
const unpricedLoading = ref(false)
const { unpriced } = useModelBadges()
const { viewMode: unpricedListView, isCard: showUnpricedCards } = useListView('pricingUnpriced')
const unpricedKeyword = ref('')
const unpricedUpstream = ref('')
const unpricedPage = ref(1)
const unpricedPageSize = ref(20)
const hasUnpricedFilter = computed(
  () => unpricedKeyword.value.trim() !== '' || unpricedUpstream.value !== '',
)
const filteredUnpriced = computed(() => {
  const kw = unpricedKeyword.value.trim().toLowerCase()
  return unpricedItems.value.filter((row) => {
    if (unpricedUpstream.value && row.upstream_id !== unpricedUpstream.value) return false
    if (kw) {
      const hay = `${row.model_id} ${row.upstream_name}`.toLowerCase()
      if (!hay.includes(kw)) return false
    }
    return true
  })
})
const pagedUnpriced = computed(() => {
  const maxPage = Math.max(1, Math.ceil(filteredUnpriced.value.length / unpricedPageSize.value))
  const current = Math.min(Math.max(unpricedPage.value, 1), maxPage)
  const start = (current - 1) * unpricedPageSize.value
  return filteredUnpriced.value.slice(start, start + unpricedPageSize.value)
})
const unpricedEmptyTitle = computed(() =>
  hasUnpricedFilter.value ? '没有匹配的未定价模型' : '全部模型已定价',
)
const unpricedEmptyDesc = computed(() =>
  hasUnpricedFilter.value
    ? '调整关键词或上游筛选后再试。'
    : '当前已接入的模型都已配置价格规则。',
)
watch([unpricedKeyword, unpricedUpstream, unpricedPageSize], () => {
  unpricedPage.value = 1
})
watch(
  () => filteredUnpriced.value.length,
  (n) => {
    const maxPage = Math.max(1, Math.ceil(n / unpricedPageSize.value))
    if (unpricedPage.value > maxPage) unpricedPage.value = maxPage
  },
)
function clearUnpricedFilters() {
  appliedUnpricedKeyword = ''
  appliedUnpricedUpstream = ''
  unpricedKeyword.value = ''
  unpricedUpstream.value = ''
  removeQueryKeys(['model', 'upstream'])
}
function onUnpricedAction(command: string, row: UnpricedItem) {
  if (command === 'price') priceUpstream(row)
  else if (command === 'rules') viewModelRules(row)
}

async function loadUnpriced() {
  unpricedLoading.value = true
  try {
    unpricedItems.value = await pricingApi.unpriced()
    unpriced.value = unpricedItems.value.length
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    unpricedLoading.value = false
  }
}

function priceUpstream(row: UnpricedItem) {
  modelDialogRef.value?.open({ upstream_id: row.upstream_id, model_id: row.model_id })
}

// 「查看该模型已有规则」：切到规则 Tab，清掉上游过滤并把搜索词设为该模型，让跨上游的既有规则可见
function viewModelRules(row: UnpricedItem) {
  // 先消费掉旧上下文标记并清理带入其它页签的值，再保留本次要定位的模型筛选
  const prevModel = appliedModelContext
  const prevUpstream = appliedUpstreamContext
  appliedModelContext = ''
  appliedUpstreamContext = ''
  if (prevModel) clearLinkedModelFields(prevModel)
  if (prevUpstream) clearLinkedUpstreamFields(prevUpstream)
  filterUpstream.value = ''
  filterModel.value = row.model_id
  page.value = 1
  activeTab.value = 'rules'
  removeQueryKeys(['model', 'upstream', 'sub'])
  loadRules()
}

// —— Tab3 价格试算 ——
const previewForm = reactive({
  upstream_id: '',
  model_id: '',
  at: '',
  prompt_tokens: null as number | null,
  completion_tokens: null as number | null,
  cache_write_tokens: null as number | null,
  cache_read_tokens: null as number | null,
  images: null as number | null,
  image_size: '',
  video_seconds: null as number | null,
  video_resolution: '',
  video_task_type: '',
})
const previewFormRef = ref<FormInstance>()
const previewRules: FormRules = {
  upstream_id: [{ required: true, message: '请选择上游', trigger: 'change' }],
  model_id: [{ required: true, message: '请输入模型 ID', trigger: 'blur' }],
}
const previewing = ref(false)
/** 媒体参数默认收起，仅图片/视频计价时展开 */
const mediaOpen = ref<string[]>([])
const previewResp = ref<PreviewResp | null>(null)
// 上次试算后参数又变更过 → 旧结果已过期，置 stale 提示
const previewStale = ref(false)
let previewRunKey = ''

// 参数快照（顺序固定），用于判定「参数已变更」
function previewParamKey(): string {
  return JSON.stringify(previewForm)
}

function buildPreviewReq(): PreviewReq {
  const body: PreviewReq = {
    upstream_id: previewForm.upstream_id,
    model_id: previewForm.model_id.trim(),
  }
  if (previewForm.at) body.at = dayjs(previewForm.at).toISOString()
  const numKeys = ['prompt_tokens', 'completion_tokens', 'cache_write_tokens', 'cache_read_tokens', 'images'] as const
  for (const k of numKeys) {
    const v = previewForm[k]
    if (v !== null && v !== undefined) body[k] = v
  }
  // 视频秒数：数字输入，非空时转 Decimal 字符串提交（后端按秒计价，支持小数）
  if (previewForm.video_seconds !== null && previewForm.video_seconds !== undefined) {
    body.video_seconds = String(previewForm.video_seconds)
  }
  const strKeys = ['image_size', 'video_resolution', 'video_task_type'] as const
  for (const k of strKeys) {
    const v = previewForm[k]
    if (v && v.trim()) body[k] = v.trim()
  }
  return body
}

/** 试算请求序号：并发/连点回车时丢弃过期响应（慢响应不得覆盖新结果） */
let previewSeq = 0

async function runPreview() {
  if (!previewFormRef.value) return
  // 进入守卫：试算中不再并发发起（回车连点/重复提交）
  if (previewing.value) return
  try {
    await previewFormRef.value.validate()
  } catch {
    return
  }
  // 校验是异步的，期间可能有另一次试算已启动
  if (previewing.value) return
  const seq = ++previewSeq
  const runKey = previewParamKey()
  previewing.value = true
  try {
    const resp = await pricingApi.preview(buildPreviewReq())
    if (seq !== previewSeq) return
    previewResp.value = resp
    previewRunKey = runKey
    // 请求期间参数又被改动 → 结果视为过期，提示重新试算
    previewStale.value = previewParamKey() !== runKey
  } catch (e) {
    if (seq !== previewSeq) return
    ElMessage.error(errMsg(e))
  } finally {
    if (seq === previewSeq) previewing.value = false
  }
}

// Enter 触发试算；排除 el-select/textarea 及日期/下拉等弹层控件（回车用于选中/确认时误触发）
function onPreviewEnter(e: KeyboardEvent) {
  const t = e.target as HTMLElement | null
  if (!t || typeof t.tagName !== 'string') return
  const tag = t.tagName.toLowerCase()
  if (tag === 'textarea') return
  if (
    t.closest(
      '.el-select, .el-select-dropdown, .el-date-editor, .el-picker-panel, .el-cascader, .el-cascader-panel',
    )
  ) {
    return
  }
  runPreview()
}

// 已有试算结果后任何参数变更 → 旧结果置为 stale
watch(previewParamKey, () => {
  if (previewResp.value && previewRunKey && previewParamKey() !== previewRunKey) {
    previewStale.value = true
  }
})

function resetPreview() {
  previewForm.upstream_id = ''
  previewForm.model_id = ''
  previewForm.at = ''
  previewForm.prompt_tokens = null
  previewForm.completion_tokens = null
  previewForm.cache_write_tokens = null
  previewForm.cache_read_tokens = null
  previewForm.images = null
  previewForm.image_size = ''
  previewForm.video_seconds = null
  previewForm.video_resolution = ''
  previewForm.video_task_type = ''
  previewFormRef.value?.clearValidate()
  // 重置后作废在途试算响应，避免旧结果回填到已清空的表单
  previewSeq++
  previewing.value = false
  previewRunKey = ''
  previewStale.value = false
  previewResp.value = null
  mediaOpen.value = []
}

// —— Tab4 导出 ——
const exportFormat = ref<PriceExportFormat>('xml')
const exporting = ref(false)

async function doExport() {
  exporting.value = true
  try {
    const text = await pricingApi.exportText(exportFormat.value)
    downloadText(
      text,
      `nextapi-prices.${exportFormat.value}`,
      exportFormat.value === 'json'
        ? 'application/json;charset=utf-8'
        : 'application/xml;charset=utf-8',
    )
    ElMessage.success('已导出')
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    exporting.value = false
  }
}

// —— Tab 切换 ——
function onTabChange(name: string | number) {
  const tab = String(name)
  if (tab === 'unpriced') {
    if (contextModel.value && !unpricedKeyword.value) {
      unpricedKeyword.value = contextModel.value
      appliedUnpricedKeyword = contextModel.value
    }
    if (contextUpstreamId.value && !unpricedUpstream.value) {
      unpricedUpstream.value = contextUpstreamId.value
      appliedUnpricedUpstream = contextUpstreamId.value
    }
    if (!unpricedItems.value.length && !unpricedLoading.value) loadUnpriced()
  } else if (tab === 'preview') {
    if (contextModel.value && !previewForm.model_id) {
      previewForm.model_id = contextModel.value
      appliedPreviewModel = contextModel.value
    }
    if (contextUpstreamId.value && !previewForm.upstream_id) {
      previewForm.upstream_id = contextUpstreamId.value
      appliedPreviewUpstream = contextUpstreamId.value
    }
  }
}

// —— 跨子页联动：消费 ?model / ?upstream / ?sub / ?edit 查询参数 ——
const PRICING_TAB_KEYS = ['rules', 'unpriced', 'preview', 'import', 'fx'] as const

/** 回收由某模型上下文带入到未定价/试算页签的预填值（用户自己改过的值不覆盖） */
function clearLinkedModelFields(oldModel: string) {
  if (appliedUnpricedKeyword === oldModel) appliedUnpricedKeyword = ''
  if (unpricedKeyword.value === oldModel) unpricedKeyword.value = ''
  if (appliedPreviewModel === oldModel) appliedPreviewModel = ''
  if (previewForm.model_id === oldModel) previewForm.model_id = ''
}

function clearLinkedUpstreamFields(oldUpstream: string) {
  if (appliedUnpricedUpstream === oldUpstream) appliedUnpricedUpstream = ''
  if (unpricedUpstream.value === oldUpstream) unpricedUpstream.value = ''
  if (appliedPreviewUpstream === oldUpstream) appliedPreviewUpstream = ''
  if (previewForm.upstream_id === oldUpstream) previewForm.upstream_id = ''
}

function nextSubFromQuery(): string {
  const raw = route.query.sub
  return typeof raw === 'string' && (PRICING_TAB_KEYS as readonly string[]).includes(raw) ? raw : ''
}

/**
 * 把 URL 上下文同步进筛选项：
 * - 有 context 时带入；context 被清除（手动切页/点 ×）时，仅回收当初由上下文填进来的值；
 * - 返回上下游过滤是否变化，由调用方决定是否重新请求规则列表。
 */
function syncContextFilters(): boolean {
  const nextSub = nextSubFromQuery()
  const model = contextModel.value
  const prevModel = appliedModelContext
  if (model) {
    if (prevModel !== model) {
      // 新模型上下文：回收旧模型带入的其它页签预填值，并跳到规则页（除非带 sub 指定页签）
      if (prevModel) {
        if (filterModel.value === prevModel) {
          filterModel.value = ''
          page.value = 1
        }
        clearLinkedModelFields(prevModel)
      }
      activeTab.value = nextSub || 'rules'
      appliedSub = nextSub || 'rules'
    }
    if (filterModel.value !== model) {
      filterModel.value = model
      page.value = 1
    }
    appliedModelContext = model
  } else if (prevModel) {
    if (filterModel.value === prevModel) {
      filterModel.value = ''
      page.value = 1
    }
    clearLinkedModelFields(prevModel)
    appliedModelContext = ''
  }

  const upstream = contextUpstreamId.value
  const prevUpstream = appliedUpstreamContext
  let upstreamChanged = false
  if (upstream) {
    if (prevUpstream && prevUpstream !== upstream) {
      if (filterUpstream.value === prevUpstream) {
        filterUpstream.value = ''
        upstreamChanged = true
      }
      clearLinkedUpstreamFields(prevUpstream)
    }
    if (filterUpstream.value !== upstream) {
      filterUpstream.value = upstream
      upstreamChanged = true
    }
    appliedUpstreamContext = upstream
  } else if (prevUpstream) {
    if (filterUpstream.value === prevUpstream) {
      filterUpstream.value = ''
      upstreamChanged = true
    }
    clearLinkedUpstreamFields(prevUpstream)
    appliedUpstreamContext = ''
  }

  if (nextSub) {
    if (appliedSub !== nextSub) {
      activeTab.value = nextSub
      appliedSub = nextSub
    }
  } else if (appliedSub) {
    appliedSub = ''
  }
  return upstreamChanged
}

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
  if (key === 'model' || key === 'upstream') removeQueryKeys([key])
}

function gotoUpstream(upstreamId: string) {
  if (!upstreamId) return
  router.push({ name: 'models', query: { tab: 'upstreams', upstream: upstreamId } })
}

function gotoRoutesForModel(model: string) {
  if (!model) return
  router.push({ name: 'models', query: { tab: 'routes', model } })
}

function gotoRoutesForContext() {
  const query: Record<string, string> = { tab: 'routes' }
  if (contextModel.value) query.model = contextModel.value
  if (contextUpstreamId.value) {
    query.mode = 'routes'
    query.upstream = contextUpstreamId.value
  }
  router.push({ name: 'models', query })
}

/** 从路由行 / 详情抽屉带 edit=1 跳转时，加载完成后自动打开「按模型定价」 */
let editOpenToken = 0
async function maybeOpenEditDialog() {
  if (route.query.edit !== '1') return
  const model = contextModel.value
  let upstream = contextUpstreamId.value
  if (!model || !upstream) {
    removeQueryKeys(['edit'])
    return
  }
  // 面板常驻时上游列表可能早于新建/删除的上游：缺失时刷新一次再判断
  if (!upstreams.value.some((u) => u.id === upstream)) {
    const token = ++editOpenToken
    await loadUpstreams()
    if (token !== editOpenToken) return
    if (route.query.edit !== '1') return
    if (contextModel.value !== model) return
    upstream = contextUpstreamId.value
    if (!upstream) {
      removeQueryKeys(['edit'])
      return
    }
  }
  if (contextModel.value !== model || contextUpstreamId.value !== upstream) return
  removeQueryKeys(['edit'])
  await nextTick()
  modelDialogRef.value?.open({ upstream_id: upstream, model_id: model })
}

watch(filterModel, (v) => {
  if (appliedModelContext && v !== appliedModelContext) {
    const prev = appliedModelContext
    clearLinkedModelFields(prev)
    appliedModelContext = ''
    removeQueryKeys(['model'])
  }
})
watch(filterUpstream, (v) => {
  if (appliedUpstreamContext && v !== appliedUpstreamContext) {
    const prev = appliedUpstreamContext
    clearLinkedUpstreamFields(prev)
    appliedUpstreamContext = ''
    removeQueryKeys(['upstream'])
  }
})
watch(unpricedKeyword, (v) => {
  if (appliedUnpricedKeyword && v !== appliedUnpricedKeyword) {
    appliedUnpricedKeyword = ''
    removeQueryKeys(['model'])
  }
})
watch(unpricedUpstream, (v) => {
  if (appliedUnpricedUpstream && v !== appliedUnpricedUpstream) {
    appliedUnpricedUpstream = ''
    removeQueryKeys(['upstream'])
  }
})
watch(
  () => previewForm.model_id,
  (v) => {
    if (appliedPreviewModel && v !== appliedPreviewModel) {
      appliedPreviewModel = ''
      removeQueryKeys(['model'])
    }
  },
)
watch(
  () => previewForm.upstream_id,
  (v) => {
    if (appliedPreviewUpstream && v !== appliedPreviewUpstream) {
      appliedPreviewUpstream = ''
      removeQueryKeys(['upstream'])
    }
  },
)

// 面板已挂载（v-show 常驻）后再次从路由 / 上游联动跳转：同步筛选、页签与弹窗
watch(
  [() => route.query.model, () => route.query.upstream, () => route.query.sub, () => route.query.edit],
  () => {
    const upstreamChanged = syncContextFilters()
    onTabChange(activeTab.value)
    if (upstreamChanged) void loadRules()
    void maybeOpenEditDialog()
  },
)

onMounted(async () => {
  syncContextFilters()
  onTabChange(activeTab.value)
  pageLoading.value = true
  try {
    await Promise.all([loadUpstreams(), loadRules()])
  } finally {
    pageLoading.value = false
  }
  // 上游列表加载后可能把名称归一为 id，再同步一次并补拉规则
  const upstreamChanged = syncContextFilters()
  if (upstreamChanged) await loadRules()
  onTabChange(activeTab.value)
  await maybeOpenEditDialog()
})
</script>

<style scoped>
.preview-layout {
  display: grid;
  grid-template-columns: minmax(0, 1.05fr) minmax(0, 1fr);
  gap: 16px;
  align-items: start;
}
.preview-form-card :deep(.el-input),
.preview-form-card :deep(.el-select),
.preview-form-card :deep(.el-date-editor),
.preview-form-card :deep(.el-input-number) {
  max-width: 100%;
}
.preview-layout .section-card {
  position: sticky;
  top: calc(var(--nx-models-nav-h, 0px) + var(--nx-space-4));
}
.preview-advanced {
  margin: 8px 0 16px;
  border-top: 1px solid var(--nx-border-subtle);
  border-bottom: none;
}
.preview-advanced :deep(.el-collapse-item__header) {
  font-size: var(--nx-font-small);
  color: var(--nx-text-2);
}
@media (max-width: 1200px) {
  .preview-layout {
    grid-template-columns: 1fr;
  }
  .preview-layout .section-card {
    position: static;
  }
}
.filter-select {
  width: 240px;
  max-width: 100%;
}
.export-row {
  display: flex;
  align-items: center;
  gap: 14px;
  flex-wrap: wrap;
}

.currency {
  margin-left: 2px;
}
.seg-tip {
  font-size: var(--nx-font-caption);
  line-height: 1.6;
  white-space: nowrap;
}
.price-line + .price-line::before {
  content: ' · ';
  color: var(--nx-text-placeholder);
}
@media (max-width: 839px) {
  /* 手机触控：价格卡片内的折叠头 ≥ 40px（--nx-touch） */
  .price-rules :deep(.el-collapse-item__header) {
    min-height: var(--nx-touch);
  }
  .price-line {
    display: block;
  }
  .price-line + .price-line::before {
    content: none;
  }
}
.rule-expand {
  padding: 4px 16px 8px 48px;
  background: var(--nx-subtle);
}

/* 手机：价格卡片 */
.price-card-head {
  display: flex;
  align-items: center;
  flex-wrap: nowrap;
  gap: 6px;
}
.price-card-head :deep(.copy-text) {
  flex: 0 1 auto;
  min-width: 0;
}
.price-card-head :deep(.copy-text-value) {
  min-width: 0;
  white-space: normal;
  overflow-wrap: anywhere;
  word-break: break-word;
}
.price-card-upstream {
  flex: 0 1 auto;
  min-width: 0;
  max-width: 45%;
  margin-left: auto;
  overflow: hidden;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  text-overflow: ellipsis;
  white-space: nowrap;
}
.price-card-prices {
  margin-top: 8px;
}
.price-card-prices .price-line {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px;
  margin-top: 3px;
  color: var(--nx-text-2);
  font-size: var(--nx-font-small);
}
.price-card-prices .price-line + .price-line::before {
  content: none;
}
.price-rules {
  margin-top: 10px;
  border-top: 1px solid var(--nx-border-subtle);
  border-bottom: 0;
}
.price-rules :deep(.el-collapse-item__header) {
  height: auto;
  min-height: 36px;
  background: transparent;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.price-rules :deep(.el-collapse-item__wrap) {
  border-bottom: 0;
  background: transparent;
}
.price-rule {
  padding: 8px 0;
  border-top: 1px solid var(--nx-border-subtle);
}
.price-rule-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  font-size: var(--nx-font-small);
}
.price-rule-head .spacer {
  flex: 1;
}
.price-rule-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 10px;
  margin-top: 4px;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.price-rule-foot {
  display: flex;
  gap: 4px;
  margin-top: 4px;
}
.price-card-foot {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  flex-wrap: wrap;
  margin-top: 10px;
  padding-top: 10px;
  border-top: 1px solid var(--nx-border-subtle);
}

/* 手机：页名与说明在顶栏，内容区直接进 3 个主 Tab + 更多 */
/* 手机分段页签：与全局 .nx-tabs 同一套口径（inset 底 / surface 选中 / md 圆角 / 40px 触控） */
.mobile-tabs {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 4px;
  margin-bottom: var(--nx-space-3);
  overflow-x: auto;
  border: 1px solid var(--nx-border-subtle);
  border-radius: var(--nx-radius-lg);
  background: var(--nx-inset);
  scrollbar-width: none;
}
.mobile-tabs::-webkit-scrollbar {
  display: none;
}
.mobile-tab {
  flex: 1 1 0;
  min-width: 0;
  /* 触控友好：命中区不低于 40px */
  min-height: var(--nx-touch);
  height: var(--nx-touch);
  padding: 0 var(--nx-space-2);
  border: 0;
  border-radius: var(--nx-radius-md);
  background: transparent;
  color: var(--nx-text-2);
  font-size: var(--nx-font-small);
  font-weight: 500;
  white-space: nowrap;
  cursor: pointer;
  transition: background-color var(--nx-dur-fast) var(--nx-ease),
    color var(--nx-dur-fast) var(--nx-ease);
}
.mobile-tab:hover {
  background: var(--nx-hover);
  color: var(--nx-text);
}
.mobile-tab.is-active {
  background: var(--nx-surface);
  color: var(--nx-accent-hover);
  font-weight: 600;
  box-shadow: var(--nx-shadow-card);
}
.mobile-tab:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: 1px;
}
/* Element 页签头：高度与手机分段页签同档（--nx-touch 40px） */
.page-tabs :deep(.el-tabs__item) {
  height: var(--nx-touch);
  font-size: var(--nx-font-body);
}
.mobile-tab-more {
  flex: 0 0 auto;
}
.mobile-tab-more-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 0 var(--nx-space-3);
}

@media (max-width: 839px) {
  /* 手机：与 .toolbar 的 stretch 解耦，行内按钮与视图切换控件垂直居中对齐 */
  .pricing-toolbar {
    align-items: center;
  }
  .pricing-page-head {
    display: none;
  }
  /* 手机不显示 Element 的 5 页签头，改用上面的自定义 Tab */
  .page-tabs :deep(.el-tabs__header) {
    display: none;
  }

  /* 筛选两行：第一行搜索 + 上游；第二行刷新/重置/主操作/更多 */
  .pricing-toolbar > .filter-select {
    flex: 1 1 calc(50% - 4px);
    width: auto;
    min-width: 0;
  }
  .pricing-toolbar .spacer {
    display: none;
  }
  .pricing-toolbar > .el-button {
    margin-left: 0;
  }
  .pricing-toolbar > .tool-icon {
    flex: 0 0 40px;
    width: 40px;
    padding: 0;
  }
  .pricing-toolbar > .primary-action {
    flex: 1 1 auto;
    min-width: 0;
  }
  .pricing-toolbar > .mobile-more-actions {
    flex: 0 0 auto;
  }
  .pricing-toolbar > .mobile-more-actions :deep(.el-button) {
    width: 40px;
    padding: 0;
  }
}

@media (max-width: 359px) {
  /* 超窄屏：主操作独占一行，避免「更多」被挤到下一行落单 */
  .pricing-toolbar > .mobile-more-actions {
    order: 4;
    margin-left: auto;
  }
  .pricing-toolbar > .primary-action {
    order: 5;
    flex: 1 1 100%;
  }
  .pricing-toolbar > :deep(.view-toggle) {
    margin-left: 0;
  }
}

.form-subhead {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 18px 0 12px;
  padding-top: 14px;
  border-top: 1px solid var(--nx-border-subtle);
  color: var(--nx-text-2);
  font-size: var(--nx-font-small);
  font-weight: 600;
}
.form-subhead::before {
  content: '';
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--nx-accent);
}

@media (min-width: 1100px) {
  .price-cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(410px, 1fr));
    align-items: start;
  }
}
.price-skeleton {
  display: flex;
  flex-direction: column;
}
.price-skeleton-row {
  display: flex;
  align-items: center;
  gap: var(--nx-space-4);
  padding: 13px 4px;
  border-bottom: 1px solid var(--nx-border-subtle);
}
.price-skeleton-lines {
  display: flex;
  flex: 1;
  min-width: 0;
  flex-direction: column;
  gap: 6px;
}
.unpriced-body {
  min-height: 120px;
}
.unpriced-cards {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: var(--nx-space-3);
}
.unpriced-card {
  display: flex;
  flex-direction: column;
  gap: var(--nx-space-2);
}
.unpriced-card-head {
  font-weight: 600;
}
.unpriced-card-meta {
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.unpriced-card-foot {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
  margin-top: 4px;
}

.price-card-foot .spacer {
  flex: 1;
}
@media (max-width: 839px) {
  .price-card-upstream-btn,
  .unpriced-meta-link {
    display: inline-flex;
    align-items: center;
    min-height: var(--nx-touch);
  }
}
.price-card-upstream-btn,
.unpriced-meta-link {
  padding: 0;
  border: 0;
  background: none;
  font: inherit;
  cursor: pointer;
}
.price-card-upstream-btn:hover,
.unpriced-meta-link:hover {
  color: var(--nx-accent);
  text-decoration: underline;
}
.price-card-upstream-btn:focus-visible,
.unpriced-meta-link:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: 2px;
}
</style>
