<template>
  <div class="page keys-page">
    <!-- 页头只留操作区：页名与说明统一放进顶栏（HelpTip），避免正文重复提示 -->
    <div class="page-head keys-head">
      <div class="page-head-actions">
        <el-button type="primary" :icon="Plus" title="新建密钥" aria-label="新建密钥" @click="openCreate">
          新建密钥
        </el-button>
        <el-button :icon="Refresh" :loading="pageLoading" title="刷新" aria-label="刷新" @click="loadKeys">
          刷新
        </el-button>
      </div>
    </div>

    <div class="keys-section-head">
      <h2 class="keys-section-title">密钥概览</h2>
      <span class="keys-section-note">全部密钥统计（不受搜索影响） · 点击卡片筛选</span>
    </div>

    <section class="key-overview" aria-label="密钥概览与状态筛选">
      <button
        v-for="f in statusFilters"
        :key="f.value"
        type="button"
        class="key-overview-tile"
        :class="[`tone-${f.tone}`, { 'is-active': statusFilter === f.value }]"
        :disabled="f.value !== 'all' && f.count === 0 && statusFilter !== f.value"
        :aria-pressed="statusFilter === f.value"
        @click="statusFilter = f.value"
      >
        <span class="key-overview-icon"><el-icon><component :is="f.icon" /></el-icon></span>
        <span class="key-overview-label">{{ f.label }}</span>
        <strong class="key-overview-value">{{ f.count }}</strong>
        <span class="key-overview-hint">{{ f.hint }}</span>
      </button>
    </section>

    <div class="keys-section-head">
      <h2 class="keys-section-title">密钥列表</h2>
      <span class="keys-section-note">{{ filteredKeys.length }} / {{ keys.length }} 个</span>
    </div>

    <div class="keys-toolbar">
      <el-input
        v-model="searchText"
        class="keys-search"
        clearable
        :prefix-icon="Search"
        placeholder="按名称或密钥前缀搜索"
        aria-label="搜索密钥名称或前缀"
      />
      <span class="spacer" />
      <el-button v-if="hasFilter" link type="primary" @click="clearFilters">清除筛选</el-button>
      <el-button
        v-if="showCards && pagedKeys.length"
        link
        type="primary"
        @click="togglePageSelected"
      >
        {{ pageAllSelected ? '取消本页' : '全选本页' }}
      </el-button>
      <ListViewToggle v-model="listView" />
    </div>

    <div v-if="selectedCount > 0" class="keys-bulk-bar" role="region" aria-label="批量操作">
      <span class="hint">已选 <b>{{ selectedCount }}</b> 个密钥</span>
      <el-button link type="primary" size="small" :disabled="!!bulkAction" @click="clearSelection">
        清空选择
      </el-button>
      <span class="spacer" />
      <el-button
        size="small"
        plain
        type="primary"
        :loading="bulkAction === 'enable'"
        :disabled="!!bulkAction"
        @click="bulkSetEnabled(true)"
      >
        批量启用
      </el-button>
      <el-button
        size="small"
        plain
        :loading="bulkAction === 'disable'"
        :disabled="!!bulkAction"
        @click="bulkSetEnabled(false)"
      >
        批量停用
      </el-button>
      <el-button
        size="small"
        plain
        type="danger"
        :loading="bulkAction === 'delete'"
        :disabled="!!bulkAction"
        @click="bulkDelete"
      >
        批量删除
      </el-button>
    </div>

    <section v-if="listError" class="keys-surface keys-error">
      <ErrorState :message="`密钥列表加载失败：${listError}`" @retry="loadKeys" />
    </section>

    <template v-else>
      <div v-if="firstLoad && showCards" class="key-grid" aria-busy="true" aria-label="密钥加载中">
        <article v-for="i in 6" :key="i" class="key-card is-skeleton">
          <div class="key-card__top">
            <SkeletonBlock width="40px" height="40px" radius="14px" />
            <div class="key-skeleton-lines">
              <SkeletonBlock width="58%" height="16" />
              <SkeletonBlock width="42%" height="12" />
            </div>
          </div>
          <SkeletonBlock width="72%" height="12" />
          <div class="key-skeleton-metrics">
            <SkeletonBlock v-for="n in 4" :key="n" height="34" radius="10px" />
          </div>
          <div class="key-skeleton-foot">
            <SkeletonBlock width="80px" height="24" radius="8px" />
            <SkeletonBlock width="120px" height="24" radius="8px" />
          </div>
        </article>
      </div>

      <section v-else-if="firstLoad" class="keys-surface keys-list-skeleton" aria-busy="true" aria-label="密钥加载中">
        <div v-for="i in 6" :key="i" class="key-list-skeleton-row">
          <div class="key-skeleton-lines">
            <SkeletonBlock width="38%" height="15" />
            <SkeletonBlock width="24%" height="12" />
          </div>
          <SkeletonBlock width="18%" height="12" />
          <SkeletonBlock width="12%" height="12" />
          <SkeletonBlock width="64px" height="24" radius="8px" />
        </div>
      </section>

      <section v-else-if="!pagedKeys.length" class="keys-surface keys-empty">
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
      </section>

      <template v-else>
        <div v-if="showCards" class="key-grid">
          <article
            v-for="row in pagedKeys"
            :key="row.id"
            class="key-card"
            :class="`is-${keyStatus(row)}`"
          >
            <div class="key-card__top">
              <el-checkbox
                class="key-card__select"
                :model-value="selectedIds.has(row.id)"
                :aria-label="`选择密钥 ${rowName(row)}`"
                @change="(v: unknown) => setSelected(row.id, Boolean(v))"
              />
              <span class="key-avatar"><el-icon><Key /></el-icon></span>
              <div class="key-card__identity">
                <div class="key-card__name-row">
                  <h3 class="key-card__name" :title="rowName(row)">{{ rowName(row) }}</h3>
                  <StatusTag :label="statusLabel(row)" :tone="statusTone(row)" />
                  <StatusTag v-if="rotatingId === row.id" label="轮换中" tone="info" />
                </div>
                <button
                  type="button"
                  class="key-prefix mono"
                  :title="`复制前缀 ${row.prefix}`"
                  @click="onRowAction('copy', row)"
                >
                  <span>{{ row.prefix }}</span>
                  <el-icon><CopyDocument /></el-icon>
                </button>
              </div>
              <el-switch
                v-model="row.enabled"
                class="key-card__switch"
                :loading="togglingSet.has(row.id)"
                :aria-label="`启用密钥 ${row.name || row.prefix}`"
                @change="(val: boolean) => toggleEnabled(row, val)"
              />
            </div>

            <div class="key-card__models">
              <span class="key-card__caption">模型</span>
              <div class="model-chips">
                <span v-if="!row.models?.length" class="model-chip is-all">全部模型</span>
                <span v-for="m in visibleModels(row)" :key="m" class="model-chip" :title="m">{{ m }}</span>
                <span v-if="hiddenModelCount(row)" class="model-chip is-more">+{{ hiddenModelCount(row) }}</span>
              </div>
            </div>

            <div class="key-metrics">
              <div class="key-metric">
                <span class="key-metric__label">限流</span>
                <strong class="key-metric__value" :title="rateText(row)">{{ rateText(row) }}</strong>
              </div>
              <div class="key-metric">
                <span class="key-metric__label">配额</span>
                <strong class="key-metric__value" :title="quotaText(row)">{{ quotaText(row) }}</strong>
              </div>
              <div class="key-metric">
                <span class="key-metric__label">最近使用</span>
                <strong
                  class="key-metric__value"
                  :title="row.last_used_at ? fmtTime(row.last_used_at) : '从未使用'"
                >{{ usedTime(row.last_used_at) }}</strong>
              </div>
              <div class="key-metric">
                <span class="key-metric__label">到期</span>
                <strong
                  class="key-metric__value"
                  :class="expiryClass(row)"
                  :title="row.expires_at ? fmtTime(row.expires_at) : '永不过期'"
                >{{ row.expires_at ? shortTime(row.expires_at) : '永不过期' }}</strong>
              </div>
            </div>

            <div class="key-card__foot">
              <div class="key-flags">
                <span v-if="row.debug_enabled" class="key-flag">调试开启</span>
                <span v-if="row.allow_upstream_passthrough" class="key-flag">上游透传</span>
                <span v-if="isExpiringSoon(row.expires_at)" class="key-flag is-warning">即将到期</span>
              </div>
              <div class="key-card__actions">
                <el-button size="small" @click="openEdit(row)">编辑</el-button>
                <el-dropdown trigger="click" @command="(c: string) => onRowAction(c, row)">
                  <el-button size="small" :aria-label="`更多操作：${rowName(row)}`">
                    更多<el-icon class="el-icon--right"><ArrowDown /></el-icon>
                  </el-button>
                  <template #dropdown>
                    <el-dropdown-menu>
                      <el-dropdown-item command="rotate" :disabled="rotatingId === row.id">轮换</el-dropdown-item>
                      <el-dropdown-item command="copy">复制前缀</el-dropdown-item>
                      <el-dropdown-item
                        command="delete"
                        divided
                        :disabled="deletingSet.has(row.id)"
                        style="color: var(--nx-danger)"
                      >
                        {{ deletingSet.has(row.id) ? '删除中…' : '删除' }}
                      </el-dropdown-item>
                    </el-dropdown-menu>
                  </template>
                </el-dropdown>
              </div>
            </div>
          </article>
        </div>

        <section v-else class="keys-surface keys-list">
          <el-table :data="pagedKeys" size="small" row-key="id" class="keys-table">
            <el-table-column width="44" align="center" class-name="keys-select-col">
              <template #header>
                <el-checkbox
                  :model-value="pageAllSelected"
                  :indeterminate="pageSomeSelected"
                  :aria-label="`全选本页 ${pagedKeys.length} 个密钥`"
                  @change="(v: unknown) => setPageSelected(Boolean(v))"
                />
              </template>
              <template #default="{ row }">
                <el-checkbox
                  :model-value="selectedIds.has(row.id)"
                  :aria-label="`选择密钥 ${rowName(row)}`"
                  @change="(v: unknown) => setSelected(row.id, Boolean(v))"
                />
              </template>
            </el-table-column>
            <el-table-column label="密钥" :min-width="isNarrow ? 136 : 220">
              <template #default="{ row }">
                <div class="keys-table-name">
                  <strong :title="rowName(row)">{{ rowName(row) }}</strong>
                  <StatusTag :label="statusLabel(row)" :tone="statusTone(row)" />
                  <StatusTag v-if="rotatingId === row.id" label="轮换中" tone="info" />
                </div>
                <button
                  type="button"
                  class="key-prefix mono"
                  :title="`复制前缀 ${row.prefix}`"
                  @click="onRowAction('copy', row)"
                >
                  <span>{{ row.prefix }}</span>
                  <el-icon><CopyDocument /></el-icon>
                </button>
                <div
                  v-if="row.debug_enabled || row.allow_upstream_passthrough || isExpiringSoon(row.expires_at)"
                  class="key-flags keys-table-flags"
                >
                  <span v-if="row.debug_enabled" class="key-flag">调试开启</span>
                  <span v-if="row.allow_upstream_passthrough" class="key-flag">上游透传</span>
                  <span v-if="isExpiringSoon(row.expires_at)" class="key-flag is-warning">即将到期</span>
                </div>
              </template>
            </el-table-column>
            <el-table-column v-if="!isNarrow" label="模型" min-width="180">
              <template #default="{ row }">
                <div class="model-chips">
                  <span v-if="!row.models?.length" class="model-chip is-all">全部模型</span>
                  <span v-for="m in visibleModels(row)" :key="m" class="model-chip" :title="m">{{ m }}</span>
                  <span v-if="hiddenModelCount(row)" class="model-chip is-more">+{{ hiddenModelCount(row) }}</span>
                </div>
              </template>
            </el-table-column>
            <el-table-column v-if="!isNarrow && !isCompact" label="限流 / 配额" min-width="190">
              <template #default="{ row }">
                <div class="keys-table-limits">
                  <span :title="rateText(row)"><span class="hint">限流 </span>{{ rateText(row) }}</span>
                  <span :title="quotaText(row)"><span class="hint">配额 </span>{{ quotaText(row) }}</span>
                </div>
              </template>
            </el-table-column>
            <el-table-column v-if="!isNarrow && !isTablet" label="最近使用" width="120">
              <template #default="{ row }">
                <span :title="row.last_used_at ? fmtTime(row.last_used_at) : '从未使用'">{{ usedTime(row.last_used_at) }}</span>
              </template>
            </el-table-column>
            <el-table-column v-if="!isNarrow && !isTablet" label="到期" width="120">
              <template #default="{ row }">
                <span
                  :class="expiryClass(row)"
                  :title="row.expires_at ? fmtTime(row.expires_at) : '永不过期'"
                >{{ row.expires_at ? shortTime(row.expires_at) : '永不过期' }}</span>
              </template>
            </el-table-column>
            <el-table-column label="启用" :width="isNarrow ? 56 : 76" align="center">
              <template #default="{ row }">
                <el-switch
                  v-model="row.enabled"
                  :loading="togglingSet.has(row.id)"
                  :aria-label="`启用密钥 ${row.name || row.prefix}`"
                  @change="(val: boolean) => toggleEnabled(row, val)"
                />
              </template>
            </el-table-column>
            <el-table-column label="操作" :width="isNarrow ? 76 : 154" align="right">
              <template #default="{ row }">
                <el-dropdown
                  v-if="isNarrow"
                  trigger="click"
                  @command="(c: string) => onRowAction(c, row)"
                >
                  <el-button size="small" :aria-label="`密钥操作：${rowName(row)}`">
                    操作<el-icon class="el-icon--right"><ArrowDown /></el-icon>
                  </el-button>
                  <template #dropdown>
                    <el-dropdown-menu>
                      <el-dropdown-item command="edit">编辑</el-dropdown-item>
                      <el-dropdown-item command="rotate" :disabled="rotatingId === row.id">轮换</el-dropdown-item>
                      <el-dropdown-item command="copy">复制前缀</el-dropdown-item>
                      <el-dropdown-item
                        command="delete"
                        divided
                        :disabled="deletingSet.has(row.id)"
                        style="color: var(--nx-danger)"
                      >
                        {{ deletingSet.has(row.id) ? '删除中…' : '删除' }}
                      </el-dropdown-item>
                    </el-dropdown-menu>
                  </template>
                </el-dropdown>
                <template v-else>
                  <el-button size="small" :aria-label="`编辑密钥 ${rowName(row)}`" @click="openEdit(row)">编辑</el-button>
                  <el-dropdown trigger="click" @command="(c: string) => onRowAction(c, row)">
                    <el-button size="small" :aria-label="`更多操作：${rowName(row)}`">
                      更多<el-icon class="el-icon--right"><ArrowDown /></el-icon>
                    </el-button>
                    <template #dropdown>
                      <el-dropdown-menu>
                        <el-dropdown-item command="rotate" :disabled="rotatingId === row.id">轮换</el-dropdown-item>
                        <el-dropdown-item command="copy">复制前缀</el-dropdown-item>
                        <el-dropdown-item
                          command="delete"
                          divided
                          :disabled="deletingSet.has(row.id)"
                          style="color: var(--nx-danger)"
                        >
                          {{ deletingSet.has(row.id) ? '删除中…' : '删除' }}
                        </el-dropdown-item>
                      </el-dropdown-menu>
                    </template>
                  </el-dropdown>
                </template>
              </template>
            </el-table-column>
          </el-table>
        </section>

        <div class="keys-pager">
          <TablePager
            v-model:page="currentPage"
            v-model:size="pageSize"
            :total="filteredKeys.length"
            :page-sizes="[10, 20, 50]"
          />
        </div>
      </template>
    </template>

    <!-- 新建 / 编辑弹窗 -->
    <el-dialog
      v-model="dialogVisible"
      :title="dialogTitle"
      class="dlg-wide long-form keys-dialog"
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
          <div class="secret-hero">
            <span class="secret-hero-icon"><el-icon><Key /></el-icon></span>
            <div>
              <h3>密钥已生成</h3>
              <p>这是唯一一次显示完整密钥，关闭后无法再次查看。</p>
            </div>
          </div>

          <div class="secret-key-panel">
            <div class="secret-key-main">
              <span class="secret-key-label">API KEY</span>
              <div class="secret-key mono">{{ secretKey }}</div>
            </div>
            <el-button type="primary" :icon="CopyDocument" @click="copySecret">复制密钥</el-button>
          </div>

          <div class="secret-actions">
            <el-button :icon="CopyDocument" @click="copyCurl">复制调用示例</el-button>
          </div>

          <section class="secret-info">
            <div class="form-section-head">
              <div>
                <h3>调用信息</h3>
                <p>OpenAI / Anthropic / Gemini SDK 均可直接使用</p>
              </div>
            </div>
            <el-descriptions :column="1" border size="small" class="secret-desc">
              <el-descriptions-item label="网关地址">
                <CopyText :text="gatewayAddr" />
              </el-descriptions-item>
              <el-descriptions-item label="模型名">
                填写「模型」页中的对外模型名（如 <span class="mono">gpt-4o-mini</span>），别名同样可用
              </el-descriptions-item>
            </el-descriptions>
            <pre class="code">{{ curlExample }}</pre>
          </section>

          <p class="hint">
            兼容 OpenAI / Anthropic / Gemini 官方 SDK：base_url 填网关地址，api_key 填本密钥。
          </p>
        </div>
      </template>

      <!-- 表单（新建 / 编辑） -->
      <el-form
        v-else
        ref="formRef"
        :model="form"
        :rules="rules"
        label-position="top"
        class="keys-form"
        @submit.prevent
      >
        <section class="form-section">
          <div class="form-section-head">
            <div>
              <h3>基本信息</h3>
              <p>用于识别密钥与管理当前状态</p>
            </div>
          </div>
          <el-form-item label="名称">
            <el-input v-model="form.name" placeholder="名称（可留空）" clearable />
          </el-form-item>
          <el-form-item v-if="isEdit" label="启用">
            <div class="switch-line">
              <el-switch v-model="form.enabled" />
              <span class="form-hint">关闭后该密钥的调用会立即被拒绝</span>
            </div>
          </el-form-item>
        </section>

        <section class="form-section">
          <div class="form-section-head">
            <div>
              <h3>模型与限流</h3>
              <p>控制可访问的模型范围与请求频率</p>
            </div>
          </div>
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
            <p class="form-hint">支持 * 通配，每行一个；留空表示不限制。</p>
            <el-checkbox v-if="isEdit" v-model="form.modelsClear">清除模型白名单（恢复全部模型）</el-checkbox>
          </el-form-item>
          <div class="form-grid">
            <el-form-item label="RPM 限制">
              <el-input-number
                v-model="form.rpm"
                class="w-full"
                :min="0"
                :precision="0"
                :step="1"
                :controls="false"
                placeholder="留空不限"
              />
              <div class="form-hint">0 或留空 = 不限；编辑时清空输入可移除限制。</div>
            </el-form-item>
            <el-form-item label="TPM 限制">
              <el-input-number
                v-model="form.tpm"
                class="w-full"
                :min="0"
                :precision="0"
                :step="1"
                :controls="false"
                placeholder="留空不限"
              />
              <div class="form-hint form-hint-with-tip">
                <span>0 或留空 = 不限；编辑时清空输入可移除限制。</span>
                <HelpTip
                  aria-label="TPM 限额计算方式说明"
                  content="按 60 秒滑动窗口近似限额：请求前按 max_tokens 预留，完成后按实际用量结算；未传 max_tokens 时只能按窗口内已完成用量拦截。"
                />
              </div>
            </el-form-item>
          </div>
        </section>

        <section class="form-section">
          <div class="form-section-head">
            <div>
              <h3>配额与时效</h3>
              <p>设置用量上限与密钥有效期</p>
            </div>
          </div>
          <el-form-item label="用量上限" prop="quota_limit">
            <div v-if="form.quotaClear" class="form-hint">已清除（不限），如需重新设置请取消勾选「清除配额」。</div>
            <template v-else>
              <div class="field-row">
                <el-input-number
                  v-model="form.quota_limit"
                  class="quota-limit"
                  :min="0"
                  :precision="quotaPrecision"
                  :step="quotaStep"
                  :controls="false"
                  placeholder="留空 = 不限"
                />
                <el-select v-model="form.quota_unit" class="quota-select" placeholder="单位">
                  <el-option v-for="o in QUOTA_UNIT_OPTIONS" :key="o.value" :value="o.value" :label="o.label" />
                </el-select>
                <el-select v-model="form.quota_window" class="quota-select" placeholder="窗口">
                  <el-option v-for="o in QUOTA_WINDOW_OPTIONS" :key="o.value" :value="o.value" :label="o.label" />
                </el-select>
              </div>
              <p class="form-hint">设置上限时需同时选择单位和窗口；清空上限即不限。</p>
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
        </section>

        <section class="form-section is-advanced">
          <el-collapse v-model="advancedOpen" class="advanced-collapse">
            <el-collapse-item name="passthrough">
              <template #title>
                <span class="collapse-title">透传授权</span>
                <span class="collapse-hint">低频：仅在允许 /v1/upstream 透传时配置</span>
              </template>
              <el-form-item label="允许上游透传">
                <div class="switch-line">
                  <el-switch v-model="form.allow_upstream_passthrough" />
                  <span class="form-hint">
                    开启后可按下方名单调用 /v1/upstream/{name}；协议按请求体自动识别
                  </span>
                </div>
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
                <div class="switch-line">
                  <el-switch v-model="form.debug_enabled" />
                  <span class="form-hint">完整记录请求与响应（已脱敏），到期自动关闭。</span>
                </div>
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
              </el-form-item>
            </el-collapse-item>
          </el-collapse>
        </section>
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
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { ElMessage, type FormInstance, type FormRules } from 'element-plus'
import { ArrowDown, CircleCheck, CircleClose, Clock, CopyDocument, Key, Plus, Refresh, Search } from '@element-plus/icons-vue'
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
import { usePageHeader } from '@/composables/usePageHeader'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { useListView } from '@/composables/useListView'
import { invalidateUsageOptions } from '@/composables/useUsageOptions'
import EmptyState from '@/components/common/EmptyState.vue'
import HelpTip from '@/components/common/HelpTip.vue'
import ErrorState from '@/components/common/ErrorState.vue'
import StatusTag from '@/components/common/StatusTag.vue'
import TablePager from '@/components/common/TablePager.vue'
import SkeletonBlock from '@/components/common/SkeletonBlock.vue'
import ListViewToggle from '@/components/common/ListViewToggle.vue'
import type { ApiKeyRow, KeyCreateReq, QuotaUnit, QuotaWindow } from '@/api/types'

/** 更新写体：KeyCreateReq 未含 enabled，行内/编辑启用开关通过 PUT enabled 提交 */
type KeyWriteReq = KeyCreateReq & { enabled?: boolean }

const keys = ref<ApiKeyRow[]>([])
const pageLoading = ref(false)
/** 列表加载失败信息（非空时展示失败态 + 重试，而不是空表格） */
const listError = ref('')
const router = useRouter()
const togglingSet = reactive(new Set<string>())
const deletingSet = reactive(new Set<string>())
const rotatingId = ref('')
/** 批量操作选择集（跨分页保留，筛选变化时清空） */
const selectedIds = reactive(new Set<string>())
const bulkAction = ref<'' | 'enable' | 'disable' | 'delete'>('')
const { isMobile: isNarrow, isCompact, isTablet } = useBreakpoint()
// 默认视图交给断点决定：宽屏表格（信息密度高）、手机卡片（触控友好）
const { viewMode: listView, isCard: showCards } = useListView('keys', 'auto')

// —— 搜索 + 客户端分页 ——
const searchText = ref('')
type StatusFilter = 'all' | 'enabled' | 'disabled' | 'expired'
const statusFilter = ref<StatusFilter>('all')
const currentPage = ref(1)
const pageSize = ref(20)

type StatusTone = 'success' | 'warning' | 'danger' | 'info' | 'neutral'

/** 卡片「更多」菜单分发 */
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
    { value: 'all' as const, label: '全部密钥', count: counts.all, tone: 'info' as StatusTone, icon: Key, hint: '不随搜索变化' },
    { value: 'enabled' as const, label: '启用中', count: counts.enabled, tone: 'success' as StatusTone, icon: CircleCheck, hint: '可正常调用' },
    { value: 'disabled' as const, label: '已停用', count: counts.disabled, tone: 'neutral' as StatusTone, icon: CircleClose, hint: '调用会被拒绝' },
    { value: 'expired' as const, label: '已过期', count: counts.expired, tone: 'danger' as StatusTone, icon: Clock, hint: '需轮换或延期' },
  ]
})

const hasFilter = computed(() => searchText.value.trim() !== '' || statusFilter.value !== 'all')

function clearFilters() {
  searchText.value = ''
  statusFilter.value = 'all'
}

function statusLabel(row: ApiKeyRow): string {
  const status = keyStatus(row)
  if (status === 'expired') return '已过期'
  return status === 'enabled' ? '启用中' : '已停用'
}

function statusTone(row: ApiKeyRow): StatusTone {
  const status = keyStatus(row)
  if (status === 'expired') return 'danger'
  return status === 'enabled' ? 'success' : 'neutral'
}

function visibleModels(row: ApiKeyRow): string[] {
  return (row.models ?? []).slice(0, 3)
}

function hiddenModelCount(row: ApiKeyRow): number {
  return Math.max(0, (row.models?.length ?? 0) - 3)
}

function shortTime(iso?: string | null): string {
  if (!iso) return '-'
  const d = dayjs(iso)
  return d.isValid() ? d.format('YYYY-MM-DD') : '-'
}

/**
 * 「最近使用」分级展示：越近的时间给出越细的精度
 * 今天 → HH:mm；今年 → MM-DD HH:mm；更早 → YYYY-MM-DD（完整时间在 title 属性中）
 */
function usedTime(iso?: string | null): string {
  if (!iso) return '未使用'
  const d = dayjs(iso)
  if (!d.isValid()) return '-'
  const now = dayjs()
  if (d.isSame(now, 'day')) return d.format('HH:mm')
  if (d.isSame(now, 'year')) return d.format('MM-DD HH:mm')
  return d.format('YYYY-MM-DD')
}

/** 7 天内到期：卡片用警示色，避免用户错过轮换窗口 */
function isExpiringSoon(iso?: string | null): boolean {
  if (!iso) return false
  const d = dayjs(iso)
  if (!d.isValid() || d.isBefore(dayjs())) return false
  return d.diff(dayjs(), 'day') <= 7
}

function expiryClass(row: ApiKeyRow): string {
  if (keyStatus(row) === 'expired') return 'is-danger'
  if (isExpiringSoon(row.expires_at)) return 'is-warning'
  return ''
}

const pagedKeys = computed<ApiKeyRow[]>(() => {
  const start = (currentPage.value - 1) * pageSize.value
  return filteredKeys.value.slice(start, start + pageSize.value)
})

const selectedCount = computed(() => selectedIds.size)
const pageAllSelected = computed(
  () => pagedKeys.value.length > 0 && pagedKeys.value.every((r) => selectedIds.has(r.id)),
)
const pageSomeSelected = computed(
  () => pagedKeys.value.some((r) => selectedIds.has(r.id)) && !pageAllSelected.value,
)

function setSelected(id: string, selected: boolean) {
  if (selected) selectedIds.add(id)
  else selectedIds.delete(id)
}
function setPageSelected(selected: boolean) {
  for (const row of pagedKeys.value) setSelected(row.id, selected)
}
function togglePageSelected() {
  setPageSelected(!pageAllSelected.value)
}
function clearSelection() {
  selectedIds.clear()
}

watch([searchText, statusFilter], () => {
  currentPage.value = 1
  clearSelection()
})
// 列表刷新后移除已不存在的选择（删除/过滤后的陈旧 id）
watch(keys, (list) => {
  const ids = new Set(list.map((k) => k.id))
  for (const id of [...selectedIds]) {
    if (!ids.has(id)) selectedIds.delete(id)
  }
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

/** 金额配额允许小数（后端 NUMERIC(20,10)），Token 配额为整数 */
const quotaPrecision = computed(() => (form.quota_unit === 'tokens' || !form.quota_unit ? 0 : 6))
const quotaStep = computed(() => (form.quota_unit === 'tokens' || !form.quota_unit ? 1000 : 0.01))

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

/** 加载序号：手动刷新 / 操作后刷新并发时丢弃过期响应 */
let loadSeq = 0

async function loadKeys() {
  const seq = ++loadSeq
  pageLoading.value = true
  try {
    const rows = await keyApi.list()
    if (seq !== loadSeq) return
    keys.value = rows
    listError.value = ''
  } catch (e) {
    if (seq !== loadSeq) return
    listError.value = errMsg(e)
    ElMessage.error(errMsg(e))
  } finally {
    if (seq === loadSeq) pageLoading.value = false
  }
}

// 页面说明统一放顶栏 HelpTip（正文里的安全提示已单独展示，不再逐字重复）
const KEYS_HELP = '密钥格式为 sk-nx-…，完整值只在创建或轮换时显示一次。'
const { setHeader, clearHeader } = usePageHeader()
setHeader({ help: KEYS_HELP })
onBeforeUnmount(clearHeader)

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
  return parts.length ? parts.join(' · ') : '不限'
}

function quotaText(row: ApiKeyRow): string {
  if (row.quota_limit == null) return '不限'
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
    // 开关本身已反馈状态，成功不再弹提示，避免逐次打扰；失败才提示并回滚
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

/** 批量启用/停用：跳过状态已一致的密钥，返回成功/失败数 */
async function bulkSetEnabled(enabled: boolean) {
  if (bulkAction.value) return
  const rows = keys.value.filter((k) => selectedIds.has(k.id) && k.enabled !== enabled)
  if (!rows.length) {
    ElMessage.info(enabled ? '所选密钥均已启用' : '所选密钥均已停用')
    return
  }
  bulkAction.value = enabled ? 'enable' : 'disable'
  let ok = 0
  let fail = 0
  try {
    for (const row of rows) {
      try {
        const updated = await keyApi.update(row.id, { enabled } as KeyWriteReq)
        Object.assign(row, updated)
        selectedIds.delete(row.id)
        ok += 1
      } catch {
        fail += 1
      }
    }
    if (fail === 0) ElMessage.success(`已${enabled ? '启用' : '停用'} ${ok} 个密钥`)
    else if (ok === 0) ElMessage.error(`批量${enabled ? '启用' : '停用'}失败，请稍后重试`)
    else ElMessage.warning(`已${enabled ? '启用' : '停用'} ${ok} 个，${fail} 个失败`)
    if (ok > 0) invalidateUsageOptions()
  } finally {
    bulkAction.value = ''
  }
}

/** 批量删除：一次确认后逐个调用删除，汇总成功/失败数 */
async function bulkDelete() {
  if (bulkAction.value) return
  const rows = keys.value.filter((k) => selectedIds.has(k.id))
  if (!rows.length) return
  const names = rows.slice(0, 3).map(rowName).join('、')
  const more = rows.length > 3 ? ` 等 ${rows.length} 个` : ''
  const ok = await confirmDanger({
    title: '批量删除密钥',
    message: `将删除 ${rows.length} 个密钥（${names}${more}）。使用这些密钥的请求会立刻全部失败，且无法恢复。`,
    confirmText: `删除 ${rows.length} 个密钥`,
  })
  if (!ok) return
  bulkAction.value = 'delete'
  let okCount = 0
  let failCount = 0
  try {
    for (const row of rows) {
      try {
        await keyApi.remove(row.id)
        selectedIds.delete(row.id)
        okCount += 1
      } catch {
        failCount += 1
      }
    }
    if (failCount === 0) ElMessage.success(`已删除 ${okCount} 个密钥`)
    else if (okCount === 0) ElMessage.error('批量删除失败，请稍后重试')
    else ElMessage.warning(`已删除 ${okCount} 个，${failCount} 个失败`)
    if (okCount > 0) invalidateUsageOptions()
    await loadKeys()
  } finally {
    bulkAction.value = ''
  }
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
    invalidateUsageOptions()
    loadKeys()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    deletingSet.delete(row.id)
  }
}

async function rotateKey(row: ApiKeyRow) {
  // 行级守卫：已有轮换在进行中时不再发起（rotatingId 同时驱动「轮换中」标记与按钮禁用）
  if (rotatingId.value) return
  const ok = await confirmDanger({
    title: '轮换密钥',
    message: `将为「${rowName(row)}」生成新密钥，旧密钥立刻失效，需同步更新所有客户端。`,
    confirmText: '确认轮换',
  })
  if (!ok) return
  // 确认期间可能已有另一次轮换启动
  if (rotatingId.value) return
  rotatingId.value = row.id
  try {
    const resp = await keyApi.rotate(row.id)
    secretKey.value = resp.key
    isEdit.value = false
    invalidateUsageOptions()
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
  base.quota_limit = row.quota_limit == null ? null : Number(row.quota_limit)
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
      invalidateUsageOptions()
      ElMessage.success('密钥已更新')
      disarm()
      dialogVisible.value = false
    } else {
      const resp = await keyApi.create(body)
      secretKey.value = resp.key
      invalidateUsageOptions()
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
/* ==========================================================================
   密钥页
   - 视觉：ColorOS 的大圆角白卡、分组信息、彩色图标底座
   - 结构：HarmonyOS 的清晰层级、40px 触控、断点响应
   ========================================================================== */
.keys-page {
  --key-radius: 20px;
  --key-tile-radius: 20px;
}

/* ---------- 页头（纯操作区，说明统一进顶栏 HelpTip） ---------- */
.keys-head {
  align-items: center;
}
/* 只有一个子元素时仍靠右对齐，与用量页页头保持一致 */
.keys-head .page-head-actions {
  margin-left: auto;
}

/* ---------- 分组标题 ---------- */
.keys-section-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  margin: 0 2px 10px;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
}
.keys-section-title {
  margin: 0;
  color: var(--nx-text-2);
  font-size: inherit;
  font-weight: 600;
  line-height: inherit;
}
.keys-section-note {
  color: var(--nx-text-3);
  font-weight: 400;
  font-variant-numeric: tabular-nums;
}

/* ---------- 概览 / 状态筛选 ---------- */
.key-overview {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 12px;
  margin-bottom: 16px;
}
.key-overview-tile {
  appearance: none;
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  min-width: 0;
  min-height: 142px;
  padding: 16px;
  border: 0;
  border-radius: var(--key-tile-radius);
  background: var(--nx-surface);
  color: var(--nx-text);
  text-align: left;
  cursor: pointer;
  box-shadow: var(--nx-shadow-card);
  transition:
    transform var(--nx-dur-fast) var(--nx-ease),
    box-shadow var(--nx-dur-fast) var(--nx-ease),
    background-color var(--nx-dur-fast) var(--nx-ease);
}
.key-overview-tile:hover {
  transform: translateY(-1px);
  box-shadow: var(--nx-shadow-pop);
}
.key-overview-tile.is-active {
  background: linear-gradient(180deg, var(--nx-surface) 0%, var(--nx-accent-50) 100%);
  box-shadow: inset 0 0 0 2px var(--nx-accent);
}
.key-overview-tile.is-active:hover {
  transform: none;
}
.key-overview-tile:disabled {
  opacity: 0.48;
  cursor: not-allowed;
  transform: none;
  box-shadow: none;
}
.key-overview-icon {
  display: grid;
  place-items: center;
  width: 40px;
  height: 40px;
  margin-bottom: 8px;
  border-radius: 13px;
  background: var(--nx-info-soft);
  color: var(--nx-info);
  font-size: 20px;
}
.tone-success .key-overview-icon {
  background: var(--nx-success-soft);
  color: var(--nx-success);
}
.tone-neutral .key-overview-icon {
  background: var(--nx-inset);
  color: var(--nx-text-3);
}
.tone-danger .key-overview-icon {
  background: var(--nx-danger-soft);
  color: var(--nx-danger);
}
.tone-info .key-overview-icon {
  background: var(--nx-accent-soft);
  color: var(--nx-accent);
}
.key-overview-label {
  color: var(--nx-text-2);
  font-size: var(--nx-font-small);
  line-height: 1.4;
}
.key-overview-value {
  margin-top: 1px;
  color: var(--nx-text);
  font-size: 28px;
  font-weight: 600;
  line-height: 1.15;
  font-variant-numeric: tabular-nums;
}
.key-overview-hint {
  margin-top: auto;
  padding-top: 6px;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.4;
}

/* ---------- 搜索栏 ---------- */
.keys-toolbar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px;
  margin-bottom: 16px;
}
.keys-search {
  width: 420px;
  max-width: 100%;
}
.keys-search :deep(.el-input__wrapper) {
  min-height: 44px;
  padding: 0 14px;
  border-radius: var(--nx-radius-round);
  background: var(--nx-surface);
  box-shadow: 0 0 0 1px var(--nx-border-subtle) inset;
}
.keys-search :deep(.el-input__wrapper:hover) {
  box-shadow: 0 0 0 1px var(--nx-border-strong) inset;
}
.keys-search :deep(.el-input__wrapper.is-focus) {
  box-shadow:
    0 0 0 2px var(--nx-focus-ring-soft),
    0 0 0 1px var(--nx-accent) inset;
}
.keys-toolbar .spacer {
  flex: 1;
}

/* ---------- 列表容器 ---------- */
.keys-surface {
  padding: 12px 16px;
  border-radius: var(--key-radius);
  background: var(--nx-surface);
  box-shadow: var(--nx-shadow-card);
}
.keys-empty {
  padding: 24px 16px;
}
.keys-error {
  padding: 20px 16px;
}
.keys-pager {
  margin-top: 18px;
}

/* ---------- 列表视图 ---------- */
.keys-list {
  padding: 6px 14px;
}
.keys-table {
  --el-table-border-color: var(--nx-border-subtle);
  --el-table-header-bg-color: transparent;
  --el-table-tr-bg-color: transparent;
  --el-table-row-hover-bg-color: var(--nx-hover);
  background: transparent;
}
.keys-table :deep(.el-table__inner-wrapper::before) {
  display: none;
}
.keys-table :deep(th.el-table__cell) {
  color: var(--nx-text-3);
  font-weight: 500;
}
.keys-table :deep(td.el-table__cell) {
  padding: 10px 0;
}
.keys-table-name {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  min-width: 0;
}
.keys-table-name strong {
  max-width: 180px;
  overflow: hidden;
  color: var(--nx-text);
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.keys-table .key-prefix {
  margin-top: 3px;
}
.keys-table-flags {
  margin-top: 3px;
}
.keys-table-limits {
  display: flex;
  flex-direction: column;
  gap: 2px;
  font-variant-numeric: tabular-nums;
}
.keys-table-limits .hint {
  display: inline-block;
  min-width: 30px;
}
.keys-list-skeleton {
  display: flex;
  flex-direction: column;
  gap: 0;
}
.key-list-skeleton-row {
  display: flex;
  align-items: center;
  gap: 18px;
  padding: 13px 4px;
  border-bottom: 1px solid var(--nx-border-subtle);
}
.key-list-skeleton-row:last-child {
  border-bottom: 0;
}
.key-list-skeleton-row .key-skeleton-lines {
  flex: 1;
  min-width: 0;
}

/* ---------- 密钥卡片 ---------- */
.key-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(340px, 1fr));
  gap: 16px;
  align-items: stretch;
}
.key-card {
  position: relative;
  display: flex;
  flex-direction: column;
  min-width: 0;
  padding: 18px;
  border-radius: var(--key-radius);
  background: var(--nx-surface);
  box-shadow: var(--nx-shadow-card);
  overflow: hidden;
  transition:
    transform var(--nx-dur-fast) var(--nx-ease),
    box-shadow var(--nx-dur-fast) var(--nx-ease);
}
.key-card::before {
  content: '';
  position: absolute;
  inset: 0;
  z-index: 0;
  pointer-events: none;
  background: radial-gradient(
    90% 70% at 100% 0%,
    color-mix(in srgb, var(--nx-accent) 9%, transparent),
    transparent 65%
  );
}
.key-card.is-disabled::before {
  background: radial-gradient(
    90% 70% at 100% 0%,
    color-mix(in srgb, var(--nx-info) 8%, transparent),
    transparent 65%
  );
}
.key-card.is-expired::before {
  background: radial-gradient(
    90% 70% at 100% 0%,
    color-mix(in srgb, var(--nx-danger) 8%, transparent),
    transparent 65%
  );
}
.key-card > * {
  position: relative;
  z-index: 1;
}
.key-card:hover {
  transform: translateY(-2px);
  box-shadow: var(--nx-shadow-pop);
}
.key-card.is-skeleton {
  pointer-events: none;
  box-shadow: none;
}
.key-card.is-skeleton::before {
  display: none;
}
.key-card.is-skeleton:hover {
  transform: none;
  box-shadow: none;
}

.key-card__top {
  display: flex;
  align-items: flex-start;
  gap: 12px;
}
.key-avatar {
  display: grid;
  place-items: center;
  flex: none;
  width: 40px;
  height: 40px;
  border-radius: 13px;
  background: var(--nx-accent-soft);
  color: var(--nx-accent);
  font-size: 19px;
}
.key-card.is-disabled .key-avatar {
  background: var(--nx-inset);
  color: var(--nx-text-3);
}
.key-card.is-expired .key-avatar {
  background: var(--nx-danger-soft);
  color: var(--nx-danger);
}
.key-card__identity {
  flex: 1;
  min-width: 0;
}
.key-card__name-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  min-width: 0;
}
.key-card__name {
  min-width: 0;
  max-width: 100%;
  margin: 0;
  overflow: hidden;
  color: var(--nx-text);
  font-size: var(--nx-font-title);
  font-weight: 600;
  line-height: 1.35;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.key-card__switch {
  flex: none;
  margin-top: 2px;
}
.key-prefix {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  max-width: 100%;
  margin-top: 5px;
  padding: 2px 8px;
  border: 0;
  border-radius: 8px;
  background: var(--nx-inset);
  color: var(--nx-text-2);
  font-size: var(--nx-font-caption);
  line-height: 1.7;
  cursor: pointer;
  transition:
    background-color var(--nx-dur-fast) var(--nx-ease),
    color var(--nx-dur-fast) var(--nx-ease);
}
.key-prefix > span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.key-prefix .el-icon {
  flex: none;
  font-size: 12px;
  opacity: 0.7;
}
.key-prefix:hover {
  background: var(--nx-accent-soft);
  color: var(--nx-accent);
}

.key-card__models {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  min-width: 0;
  margin-top: 14px;
}
.key-card__caption {
  flex: none;
  padding-top: 2px;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
}
.model-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  min-width: 0;
}
.model-chip {
  max-width: 180px;
  overflow: hidden;
  padding: 2px 8px;
  border-radius: 8px;
  background: var(--nx-inset);
  color: var(--nx-text-2);
  font-size: var(--nx-font-caption);
  line-height: 1.6;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.model-chip.is-all {
  background: var(--nx-accent-soft);
  color: var(--nx-accent);
}
.model-chip.is-more {
  padding-right: 0;
  padding-left: 0;
  background: transparent;
  color: var(--nx-text-3);
}

.key-metrics {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px 12px;
  margin-top: 14px;
  padding: 12px 14px;
  border-radius: 14px;
  background: var(--nx-subtle);
}
.key-metric {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}
.key-metric__label {
  color: var(--nx-text-3);
  font-size: 11px;
  line-height: 1.4;
}
.key-metric__value {
  overflow: hidden;
  color: var(--nx-text);
  font-size: var(--nx-font-caption);
  font-weight: 600;
  line-height: 1.5;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-variant-numeric: tabular-nums;
}
.key-metric__value.is-warning {
  color: var(--nx-warning);
}
.key-metric__value.is-danger {
  color: var(--nx-danger);
}

.key-card__foot {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 14px;
  padding-top: 12px;
  border-top: 1px solid var(--nx-border-subtle);
}
.key-flags {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  min-width: 0;
}
.key-flag {
  padding: 1px 7px;
  border-radius: 6px;
  background: var(--nx-inset);
  color: var(--nx-text-3);
  font-size: 11px;
  line-height: 1.7;
}
.key-flag.is-warning {
  background: var(--nx-warning-soft);
  color: var(--nx-warning);
}
.key-card__actions {
  display: flex;
  gap: 4px;
  margin-left: auto;
}

/* ---------- 骨架 ---------- */
.key-skeleton-lines {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 7px;
  min-width: 0;
}
.key-skeleton-metrics {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
  margin-top: 14px;
}
.key-skeleton-foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 16px;
}
.key-card.is-skeleton > .skeleton-block {
  margin-top: 14px;
}

.keys-form {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.form-section {
  padding: 16px;
  border-radius: 18px;
  background: var(--nx-surface);
  box-shadow: var(--nx-shadow-card);
}
.form-section-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 14px;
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
.keys-form :deep(.el-form-item) {
  margin-bottom: 16px;
}
.keys-form :deep(.el-form-item:last-child) {
  margin-bottom: 0;
}
.keys-form :deep(.el-form-item__content) {
  flex-wrap: wrap;
}
.keys-form :deep(.el-form-item__label) {
  padding-bottom: 6px;
  color: var(--nx-text-2);
  font-size: var(--nx-font-caption);
  line-height: 1.4;
}
.form-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0 16px;
}
.form-hint {
  width: 100%;
  margin: 6px 0 0;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
}
/* 长说明折叠进 HelpTip：提示行只保留一句话，问号紧随其后 */
.form-hint-with-tip {
  display: flex;
  align-items: center;
  gap: 4px;
}
.switch-line {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px;
}
.switch-line .form-hint {
  margin: 0;
}
.field-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
.quota-limit {
  width: 160px;
}
.quota-select {
  width: 136px;
}
.date-field {
  width: 100%;
  max-width: 320px;
}

.form-section.is-advanced {
  padding: 4px 8px;
}
.advanced-collapse {
  border: 0;
}
.advanced-collapse :deep(.el-collapse-item__header) {
  height: auto;
  min-height: 48px;
  padding: 10px 8px;
  border-bottom: 0;
  background: transparent;
  font-size: var(--nx-font-body);
  line-height: 1.5;
}
.advanced-collapse :deep(.el-collapse-item__wrap) {
  border-bottom: 0;
  background: transparent;
}
.advanced-collapse :deep(.el-collapse-item__content) {
  padding: 4px 8px 12px;
}
.collapse-title {
  color: var(--nx-text);
  font-weight: 600;
}
.collapse-hint {
  margin-left: 8px;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}

/* ---------- 完整密钥 ---------- */
.secret-view {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  width: 100%;
  gap: 0;
}
.secret-hero {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 4px 0 16px;
}
.secret-hero-icon {
  display: grid;
  place-items: center;
  flex: none;
  width: 48px;
  height: 48px;
  border-radius: 16px;
  background: var(--nx-accent-soft);
  color: var(--nx-accent);
  font-size: 24px;
}
.secret-hero h3 {
  margin: 0;
  color: var(--nx-text);
  font-size: var(--nx-font-lg);
  font-weight: 600;
  line-height: 1.35;
}
.secret-hero p {
  margin: 3px 0 0;
  color: var(--nx-text-3);
  font-size: var(--nx-font-small);
  line-height: 1.5;
}
.secret-key-panel {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 12px;
  padding: 16px;
  border-radius: 18px;
  background: var(--nx-surface);
  box-shadow: var(--nx-shadow-card);
}
.secret-key-main {
  flex: 1;
  min-width: 220px;
}
.secret-key-label {
  color: var(--nx-text-3);
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.12em;
}
.secret-key {
  margin-top: 4px;
  color: var(--nx-text);
  font-size: var(--nx-font-body);
  line-height: 1.6;
  word-break: break-all;
}
.secret-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 12px;
}
.secret-info {
  margin-top: 12px;
  padding: 16px;
  border-radius: 18px;
  background: var(--nx-surface);
  box-shadow: var(--nx-shadow-card);
}
.secret-desc {
  width: 100%;
}
.secret-info .code {
  margin-top: 12px;
  background: var(--nx-inset);
  color: var(--nx-text);
}
.code {
  width: 100%;
  box-sizing: border-box;
  margin: 0;
  padding: 10px 12px;
  background: var(--nx-inset);
  border: 1px solid var(--nx-border-subtle);
  border-radius: var(--nx-radius);
  font-size: var(--nx-font-caption);
  line-height: 1.6;
  white-space: pre-wrap;
  word-break: break-all;
}

/* ==========================================================================
   响应式
   ========================================================================== */
@media (max-width: 1099px) {
  .key-overview {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

@media (max-width: 839px) {
  /* 页名在顶栏，说明进顶栏问号；正文只留新建/刷新操作 */
  .keys-search {
    flex: 1 1 240px;
    width: auto;
  }
  .keys-toolbar {
    flex-wrap: wrap;
  }
  .keys-toolbar .spacer {
    display: none;
  }
  .form-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}

@media (max-width: 380px) {
  .key-metrics {
    grid-template-columns: minmax(0, 1fr);
  }
}

@media (max-width: 599px) {
  .keys-head .page-head-actions {
    width: 100%;
  }
  .keys-head .page-head-actions .el-button {
    flex: 1;
  }
  .key-overview {
    gap: 10px;
  }
  .keys-page {
    --key-radius: 20px;
    --key-tile-radius: 20px;
  }
  .key-overview-tile {
    min-height: 124px;
    padding: 14px;
  }
  .key-overview-value {
    font-size: 24px;
  }
  .keys-search {
    flex: 1 1 100%;
    width: 100%;
  }
  .key-grid {
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
  }
  .keys-list {
    padding: 4px 10px;
  }
  .keys-table :deep(td.el-table__cell) {
    padding: 9px 0;
  }
  .keys-table-name strong {
    max-width: 120px;
  }
  .key-list-skeleton-row {
    flex-wrap: wrap;
    gap: 8px 14px;
  }
  .key-list-skeleton-row .key-skeleton-lines {
    flex-basis: 100%;
  }
  .key-card {
    padding: 16px;
  }
  .key-card__name {
    font-size: var(--nx-font-body);
  }
  .key-metrics {
    gap: 8px 10px;
    padding: 10px 12px;
  }
  .key-metric__value {
    font-size: var(--nx-font-small);
  }
  .key-card__foot {
    align-items: flex-start;
  }
  .key-card__actions {
    width: 100%;
    justify-content: flex-end;
  }
  .form-section {
    padding: 14px;
    border-radius: 16px;
  }
  .secret-key-panel {
    align-items: stretch;
    padding: 14px;
  }
  .secret-key-main {
    min-width: 0;
  }
  .secret-key-panel > .el-button {
    width: 100%;
  }
  .secret-info {
    padding: 14px;
  }
  .quota-limit,
  .quota-select,
  .date-field {
    width: 100%;
    max-width: none;
  }
}
</style>

<!-- 弹窗外壳被 teleport 到 body，scoped 选择器命中不到，单独用全局样式约束 -->
<style>
.keys-dialog .el-dialog__body {
  padding: 16px 20px 20px;
  background: var(--nx-canvas);
}
.keys-dialog .el-dialog__header,
.keys-dialog .el-dialog__footer {
  background: var(--nx-surface);
}
.keys-dialog .el-dialog__footer {
  padding-top: 12px;
  border-top: 1px solid var(--nx-border-subtle);
}
@media (min-width: 840px) {
  .keys-dialog {
    display: flex;
    flex-direction: column;
    max-height: calc(100vh - 48px);
    margin: 24px auto !important;
  }
  .keys-dialog .el-dialog__header,
  .keys-dialog .el-dialog__footer {
    flex: none;
  }
  .keys-dialog .el-dialog__body {
    flex: 1;
    min-height: 0;
    max-height: none;
    overflow-y: auto;
  }
}
@media (max-width: 599px) {
  .keys-dialog .el-dialog__body {
    padding: 12px;
  }
}
.keys-bulk-bar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px;
  margin-bottom: 14px;
  padding: 10px 14px;
  border: 1px solid var(--nx-accent-soft);
  border-radius: var(--nx-radius-md);
  background: var(--nx-surface);
  box-shadow: var(--nx-shadow-card);
}
.keys-bulk-bar .spacer {
  flex: 1;
}
.key-card__select {
  flex: none;
  height: 40px;
  margin-right: -4px;
}
.keys-select-col :deep(.cell) {
  padding-left: 0;
  padding-right: 0;
}
</style>
