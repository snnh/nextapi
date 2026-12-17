<template>
  <div class="section-body">
    <div class="section-head">
      <div class="section-head-main">
        <h2 class="section-title" tabindex="-1">请求日志</h2>
        <span class="hint">筛选条件写入网址，可直接分享。</span>
      </div>
      <div class="section-head-actions">
        <el-tooltip
          content="按当前筛选导出，最多 10 万行"
          placement="top"
        >
          <el-button
            type="primary"
            :plain="!isMobile"
            :text="isMobile"
            :icon="Download"
            :loading="exporting"
            title="CSV 导出"
            aria-label="CSV 导出"
            @click="exportCsv"
          >
            <span v-if="!isMobile">CSV 导出</span>
          </el-button>
        </el-tooltip>
        <el-dropdown trigger="click" @command="onLogMoreCommand">
          <el-button aria-label="更多日志操作">
            更多<el-icon class="el-icon--right"><ArrowDown /></el-icon>
          </el-button>
          <template #dropdown>
            <el-dropdown-menu>
              <el-dropdown-item command="cleanup" :icon="Delete">
                清理旧日志
              </el-dropdown-item>
            </el-dropdown-menu>
          </template>
        </el-dropdown>
      </div>
    </div>

    <!-- 日志专属筛选：共享时间/模型/Key/上游/结果等统一在页面顶部筛选条设置。 -->
    <div class="log-quick-filters">
      <span class="quick-label">
        日志筛选<span v-if="activeLogFilterCount" class="filter-count">{{ activeLogFilterCount }}</span>
      </span>
      <span class="quick-summary" :title="activeSummary">{{ activeSummary }}</span>
      <span v-if="rangePreset === 'all'" class="quick-warning">全部时间可能超时</span>
      <span class="spacer" />
      <!-- 连续浏览（游标模式）直接开关：原来藏在「更多」下拉里，深页浏览时不易发现 -->
      <el-button
        class="quick-cursor"
        :class="{ 'is-active': cursorMode }"
        :type="cursorMode ? 'primary' : undefined"
        :plain="cursorMode"
        :icon="Sort"
        :aria-pressed="cursorMode"
        :aria-label="cursorMode ? '退出连续浏览' : '开启连续浏览'"
        :title="cursorMode ? '连续浏览中：向下追加加载，深页不退化' : '连续浏览：逐页追加加载，深页不退化'"
        @click="toggleCursorMode"
      >
        <span v-if="!isMobile">{{ cursorMode ? '退出连续浏览' : '连续浏览' }}</span>
      </el-button>
      <el-popover
        v-model:visible="quickMoreOpen"
        placement="bottom-end"
        :width="isMobile ? 300 : 360"
        trigger="click"
      >
        <template #reference>
          <el-button :icon="Filter" :title="`已启用 ${activeLogFilterCount} 条筛选`">
            {{ isMobile ? '筛选' : '日志条件' }}
          </el-button>
        </template>
        <div class="quick-more">
          <div class="quick-more-title">日志专属条件</div>
          <div class="quick-more-row">
            <el-input
              v-model="statusStr"
              type="number"
              placeholder="精确状态码"
              clearable
              aria-label="精确状态码"
              @keyup.enter="applyQuickFilters"
            />
            <el-input
              v-model="requestId"
              placeholder="request_id"
              clearable
              aria-label="request_id"
              @keyup.enter="applyQuickFilters"
            />
          </div>
          <div class="quick-more-actions">
            <el-button @click="resetLogFilters">重置</el-button>
            <el-button type="primary" @click="applyQuickFilters">应用</el-button>
          </div>
          <p class="hint">其余条件（时间/模型/Key/上游等）用页面顶部筛选条，两段共用。</p>
        </div>
      </el-popover>
      <el-button
        class="quick-refresh"
        circle
        :icon="Refresh"
        aria-label="刷新日志"
        title="刷新日志"
        @click="refresh"
      />
    </div>

    <!-- 日志表格 -->
    <el-card shadow="never" class="section-card">
      <div class="table-head">
        <span class="hint">{{ resultCountLabel }}</span>
        <span v-if="lastLoadedAt" class="hint" :title="fmtTime(lastLoadedAt)">
          更新于 {{ fmtLogTime(lastLoadedAt) }}
        </span>
        <div class="spacer" />
        <ListViewToggle v-model="listView" />
        <el-popover v-if="showList && !isMobile && !isCompact" placement="bottom-end" :width="200" trigger="click">
          <template #reference>
            <el-button :icon="Setting" text size="small" title="选择显示列" aria-label="选择显示列" />
          </template>
          <div class="log-col-picker">
            <div class="log-col-picker__head">
              <span>显示列</span>
              <el-button link type="primary" size="small" @click="resetLogCols">恢复默认</el-button>
            </div>
            <el-checkbox-group v-model="logCols">
              <el-checkbox v-for="c in LOG_COLUMNS" :key="c.key" :value="c.key">
                {{ c.label }}
              </el-checkbox>
            </el-checkbox-group>
            <p class="hint">时间 / 模型 / 状态 / 操作固定显示。</p>
          </div>
        </el-popover>
        <HelpTip
          content="日志异步写入，最近几秒可能尚未入库。Token 列：P 输入、C 输出、Cache 缓存读；排序仅作用于当前页"
          aria-label="日志口径说明"
        />
      </div>
      <el-alert
        v-if="listError && displayRows.length"
        class="stale-alert"
        type="warning"
        show-icon
        :closable="false"
        :title="`刷新失败，当前显示上次成功的数据：${listError}`"
      />
      <template v-if="listError && !displayRows.length">
        <div v-loading="loading">
          <ErrorState title="请求日志加载失败" :message="listError" @retry="refresh" />
        </div>
      </template>
      <template v-else>
      <el-table
        v-if="showList"
        :data="cursorMode ? cursorRows : rows"
        v-loading="loading"
        class="log-table"
        size="small"
        :max-height="tableMaxHeight"
        @row-click="openDetail"
      >
        <template #empty>
          <div v-if="loading" class="log-skeleton" aria-busy="true" aria-label="日志加载中">
            <div v-for="i in 6" :key="i" class="log-skeleton-row">
              <SkeletonBlock width="88px" height="13" />
              <SkeletonBlock width="34px" height="13" />
              <SkeletonBlock width="96px" height="13" />
              <SkeletonBlock :width="i % 2 ? '44%' : '62%'" height="13" />
              <SkeletonBlock width="68px" height="13" />
            </div>
          </div>
          <EmptyState v-else title="没有匹配的日志" description="换个时间范围或筛选条件再试">
            <template #actions>
              <el-button @click="applyPreset('7d')">查看近 7 天</el-button>
              <el-button @click="applyPreset('all')">全部时间</el-button>
              <el-button v-if="activeLogFilterCount > 0" @click="resetAllFilters">清空筛选</el-button>
            </template>
          </EmptyState>
        </template>
        <el-table-column v-if="!isMobile" label="时间" width="132">
          <template #default="{ row }">
            <div class="time-cell">
              <span class="time-main" :title="fmtTime(row.ts)">{{ fmtLogTime(row.ts) }}</span>
              <span v-if="row.request_id" class="time-rid mono" :title="row.request_id">
                #{{ row.request_id.slice(-8) }}
              </span>
            </div>
          </template>
        </el-table-column>
        <el-table-column label="模型" :min-width="isMobile ? 150 : 160">
          <template #default="{ row }">
            <div class="model-cell">
              <span class="model-main" :title="row.model || '-'">{{ row.model || '-' }}</span>
              <span
                v-if="row.upstream_model && row.upstream_model !== row.model"
                class="hint"
                :title="`上游 ${row.upstream_model}`"
              >
                上游 {{ row.upstream_model }}
              </span>
              <template v-if="isMobile">
                <span class="hint">{{ fmtLogTime(row.ts) }} · {{ row.upstream_name || '未知上游' }}</span>
                <span class="hint">
                  <template v-if="row.cost_cny != null || row.cost_usd != null">¥ {{ fmtMoney(row.cost_cny) }}</template>
                  <template v-else>未计价</template>
                </span>
              </template>
            </div>
          </template>
        </el-table-column>
        <el-table-column v-if="hasLogCol('key') && !isTablet" label="Key" width="120" show-overflow-tooltip>
          <template #default="{ row }">{{ keyText(row) }}</template>
        </el-table-column>
        <el-table-column v-if="hasLogCol('upstream') && !isMobile" label="上游 / 协议" min-width="110">
          <template #default="{ row }">
            <div class="model-cell">
              <span class="model-main">{{ row.upstream_name || '-' }}</span>
              <span class="hint proto-line">
                {{ protoLabel(row.protocol_in) }} → {{ protoLabel(row.protocol_out) }}
                <el-tag
                  v-if="isConverted(row.convert_mode)"
                  size="small"
                  type="warning"
                  effect="plain"
                  class="convert-tag"
                  :title="convertLabel(row.convert_mode)"
                >
                  转换
                </el-tag>
              </span>
              <span v-if="row.error" class="row-error" :title="row.error">{{ row.error }}</span>
            </div>
          </template>
        </el-table-column>
        <el-table-column label="状态" :width="isMobile ? 92 : 118" align="center">
          <template #default="{ row }">
            <div class="status-cell">
              <el-tooltip :disabled="!row.error" :content="row.error || ''" placement="top">
                <el-tag effect="plain" :type="statusType(row.status)" size="small" :class="{ 'has-error': !!row.error }">
                  {{ row.status }}
                </el-tag>
              </el-tooltip>
              <el-tooltip
                v-if="row.degraded"
                content="该请求被降级，详情可看具体环节"
                placement="top"
              >
                <el-tag size="small" type="warning" effect="plain">降级</el-tag>
              </el-tooltip>
            </div>
            <div class="status-sub hint">
              {{ row.stream ? '流式' : '非流式' }}
              <span v-if="row.retry_count"> · 重试 {{ row.retry_count }}</span>
              <span v-if="isTablet"> · {{ fmtDur(row.latency_ms) }}</span>
            </div>
          </template>
        </el-table-column>
        <el-table-column v-if="hasLogCol('latency') && !isTablet" prop="latency_ms" label="延迟" width="96" align="right" sortable>
          <template #default="{ row }">
            <div>{{ fmtDur(row.latency_ms) }}</div>
            <div v-if="row.ttfb_ms != null" class="hint">TTFB {{ fmtDur(row.ttfb_ms) }}</div>
          </template>
        </el-table-column>
        <el-table-column v-if="hasLogCol('tokens') && !isTablet" label="Token" min-width="135" align="right">
          <template #default="{ row }">
            <div class="token-cell">
              <span>P {{ fmtTokens(row.prompt_tokens) }}</span>
              <span>C {{ fmtTokens(row.completion_tokens) }}</span>
              <span>Cache {{ fmtTokens(row.cache_read_tokens) }}</span>
            </div>
          </template>
        </el-table-column>
        <el-table-column v-if="hasLogCol('cost') && !isMobile" prop="cost_cny" label="成本" width="110" align="right" sortable>
          <template #default="{ row }">
            <div v-if="row.cost_cny != null || row.cost_usd != null" class="cost-cell">
              <div>¥ {{ fmtMoney(row.cost_cny) }}</div>
              <div>$ {{ fmtMoney(row.cost_usd) }}</div>
            </div>
            <span v-else class="hint">未计价</span>
          </template>
        </el-table-column>
        <el-table-column label="操作" :width="isMobile ? 56 : 60" :fixed="isMobile ? false : 'right'">
          <template #default="{ row }">
            <el-button
              size="small"
              link
              type="primary"
              :aria-label="`查看请求 ${row.request_id} 详情`"
              @click.stop="openDetail(row)"
            >
              详情
            </el-button>
          </template>
        </el-table-column>
      </el-table>

      <!-- 卡片视图：窄屏默认；宽屏也可切换为卡片，错误与 Token 信息更集中 -->
      <div v-else v-loading="loading && displayRows.length > 0" class="log-cards">
        <div v-if="firstLoad" class="log-skeleton" aria-busy="true" aria-label="日志加载中">
          <div v-for="i in 4" :key="i" class="log-skeleton-card">
            <SkeletonBlock width="56%" height="13" />
            <SkeletonBlock width="78%" height="13" />
            <SkeletonBlock width="40%" height="13" />
          </div>
        </div>
        <EmptyState v-else-if="!displayRows.length" title="没有匹配的日志" description="换个时间范围或筛选条件再试">
          <template #actions>
            <el-button @click="applyPreset('7d')">查看近 7 天</el-button>
            <el-button @click="applyPreset('all')">全部时间</el-button>
            <el-button v-if="activeLogFilterCount > 0" @click="resetAllFilters">清空筛选</el-button>
          </template>
        </EmptyState>
        <!-- 整卡可点：同时提供键盘可达（tabindex + role="button"），Enter/Space 打开详情 -->
        <article
          v-for="row in displayRows"
          :key="row.request_id"
          class="log-card"
          role="button"
          tabindex="0"
          :aria-label="`查看请求 ${row.request_id} 详情，模型 ${row.model || '未知'}，状态 ${row.status}`"
          @click="openDetail(row)"
          @keydown.enter="openDetailByKey($event, row)"
          @keydown.space="openDetailByKey($event, row)"
        >
          <div class="log-card-head">
            <el-tag effect="plain" :type="statusType(row.status)" size="small">{{ row.status }}</el-tag>
            <span class="log-card-model">{{ row.model || '-' }}</span>
            <div class="spacer" />
            <span class="log-card-cost">
              <template v-if="row.cost_cny != null || row.cost_usd != null">
                ¥ {{ fmtMoney(row.cost_cny) }}
              </template>
              <template v-else>未计价</template>
            </span>
          </div>
          <div class="log-card-meta hint">
            <div class="meta-list log-card-meta-row">
              <span class="meta-item" :title="fmtTime(row.ts)">{{ fmtLogTime(row.ts) }}</span>
              <span v-if="row.request_id" class="mono meta-item" :title="row.request_id">
                #{{ row.request_id.slice(-8) }}
              </span>
            </div>
            <div class="meta-list log-card-meta-row">
              <span class="meta-item">{{ row.upstream_name || '未知上游' }}</span>
              <span class="meta-item">{{ fmtDur(row.latency_ms) }}</span>
              <span v-if="row.stream" class="meta-item">流式</span>
              <el-tag v-if="row.degraded" size="small" type="warning" effect="plain" class="tag-gap">
                降级
              </el-tag>
            </div>
          </div>
          <div v-if="row.error" class="log-card-error" :title="row.error">{{ row.error }}</div>
          <div class="log-card-foot">
            <span class="hint">
              P {{ fmtTokens(row.prompt_tokens) }} · C {{ fmtTokens(row.completion_tokens) }} · Cache
              {{ fmtTokens(row.cache_read_tokens) }}
            </span>
            <div class="spacer" />
            <el-button
              size="small"
              link
              type="primary"
              :aria-label="`查看请求 ${row.request_id} 详情`"
              @click.stop="openDetail(row)"
            >
              详情
            </el-button>
          </div>
        </article>
      </div>
        <div v-if="cursorMode" class="cursor-foot">
          <span class="hint">
            已加载 {{ cursorRows.length }} 条（不统计总数）
            <template v-if="cursorCapped">，已达单次连续浏览上限 500 条，请缩小筛选范围或导出 CSV</template>
          </span>
          <el-button v-if="cursorNext" type="primary" plain :loading="cursorLoading" @click="loadMoreCursor">
            加载更多
          </el-button>
          <span v-else class="hint">没有更多了</span>
        </div>
        <TablePager
          v-else
          v-model:page="currentPage"
          v-model:size="pageSize"
          :total="total"
          :page-sizes="[20, 50, 100]"
          :reset-page-on-size-change="false"
          class="pagination"
          @update:page="onPageChange"
          @update:size="onSizeChange"
        />
      </template>
    </el-card>

    <!-- 详情抽屉 -->
    <el-drawer v-model="detailVisible" title="请求详情" :size="drawerSize">
      <div v-loading="detailLoading">
        <template v-if="detail">
          <div class="detail-stack">
            <!-- 1. 请求结果 -->
            <div class="detail-head">
              <el-tag effect="plain" :type="statusType(detail.status)" size="small">{{ detail.status }}</el-tag>
              <span class="mono rid">{{ detail.request_id }}</span>
              <el-button size="small" link type="primary" @click="copyRequestId(detail.request_id)">
                复制
              </el-button>
            </div>

            <section class="detail-card">
              <div class="detail-card-head"><h3>请求结果</h3></div>
              <el-descriptions :column="descColumn" class="detail-desc">
                <el-descriptions-item label="时间">{{ fmtTime(detail.ts) }}</el-descriptions-item>
                <el-descriptions-item label="状态">
                  <el-tag :type="statusType(detail.status)" size="small" effect="plain">{{ detail.status }}</el-tag>
                  <el-tag v-if="detail.degraded" size="small" type="warning" effect="plain" class="tag-gap">
                    降级
                  </el-tag>
                </el-descriptions-item>
                <el-descriptions-item label="延迟">{{ fmtDur(detail.latency_ms) }}</el-descriptions-item>
                <el-descriptions-item label="TTFB">{{ fmtDur(detail.ttfb_ms) }}</el-descriptions-item>
                <el-descriptions-item label="重试次数">{{ detail.retry_count }}</el-descriptions-item>
                <el-descriptions-item label="流式">{{ detail.stream ? '是' : '否' }}</el-descriptions-item>
              </el-descriptions>
            </section>

            <!-- 2. 路由信息 -->
            <section class="detail-card">
              <div class="detail-card-head"><h3>路由信息</h3></div>
              <el-descriptions :column="descColumn" class="detail-desc">
                <el-descriptions-item label="入口模型">
                  {{ detail.requested_model || detail.model }}
                  <span v-if="detail.requested_model && detail.requested_model !== detail.model" class="hint">
                    （别名）
                  </span>
                </el-descriptions-item>
                <el-descriptions-item label="实际模型">
                  {{ detail.model }}
                  <span v-if="detail.upstream_model" class="hint">（上游实际名 {{ detail.upstream_model }}）</span>
                </el-descriptions-item>
                <el-descriptions-item label="上游">{{ detail.upstream_name || '-' }}</el-descriptions-item>
                <el-descriptions-item label="Key">{{ keyText(detail) }}</el-descriptions-item>
                <el-descriptions-item label="协议链">
                  {{ protoLabel(detail.protocol_in) }} → {{ protoLabel(detail.protocol_out) }}
                </el-descriptions-item>
                <el-descriptions-item label="转换方式">{{ convertLabel(detail.convert_mode) }}</el-descriptions-item>
              </el-descriptions>
            </section>

            <!-- 3. 用量与成本 -->
            <section class="detail-card">
              <div class="detail-card-head"><h3>用量与成本</h3></div>
              <el-descriptions :column="descColumn" class="detail-desc">
                <el-descriptions-item label="输入 Token">
                  {{ fmtTokens(detail.prompt_tokens) }}
                  <HelpTip content="未缓存的输入；缓存命中量见「缓存读取」" aria-label="输入 Token 说明" />
                </el-descriptions-item>
                <el-descriptions-item label="输出 Token">{{ fmtTokens(detail.completion_tokens) }}</el-descriptions-item>
                <el-descriptions-item label="缓存写入">{{ fmtTokens(detail.cache_write_tokens) }}</el-descriptions-item>
                <el-descriptions-item label="缓存读取">{{ fmtTokens(detail.cache_read_tokens) }}</el-descriptions-item>
                <el-descriptions-item v-if="detail.images" label="图片数">{{ fmtInt(detail.images) }}</el-descriptions-item>
                <el-descriptions-item v-if="detail.image_size" label="图片尺寸">{{ detail.image_size }}</el-descriptions-item>
                <el-descriptions-item v-if="detail.video_seconds" label="视频时长">
                  {{ detail.video_seconds }}s
                </el-descriptions-item>
                <el-descriptions-item v-if="detail.video_resolution" label="视频分辨率">
                  {{ detail.video_resolution }}
                </el-descriptions-item>
                <el-descriptions-item v-if="detail.video_task_type" label="视频任务">
                  {{ detail.video_task_type }}
                </el-descriptions-item>
                <el-descriptions-item label="计价来源">
                  {{ pricingLabel(detail.pricing_source) }}
                </el-descriptions-item>
                <el-descriptions-item label="成本">
                  <span v-if="detail.cost_cny != null || detail.cost_usd != null">
                    ¥ {{ fmtMoney(detail.cost_cny) }} / $ {{ fmtMoney(detail.cost_usd) }}
                  </span>
                  <span v-else class="hint">未配置价格</span>
                </el-descriptions-item>
              </el-descriptions>
            </section>

            <!-- 4. 原始记录 -->
            <section class="detail-card">
              <div class="detail-card-head"><h3>原始记录</h3></div>

              <div v-if="detail?.error" class="error-block">Error: {{ detail.error }}</div>

              <el-collapse v-model="detailOpen" class="json-cards">
                <el-collapse-item title="usage_raw" name="usage_raw">
                  <pre class="mono">{{ jsonText(detail?.usage_raw) || '-' }}</pre>
                </el-collapse-item>
                <el-collapse-item title="price_used" name="price_used">
                  <pre class="mono">{{ jsonText(detail?.price_used) || '-' }}</pre>
                </el-collapse-item>
                <el-collapse-item title="fx_snapshot" name="fx_snapshot">
                  <pre class="mono">{{ jsonText(detail?.fx_snapshot) || '-' }}</pre>
                </el-collapse-item>
                <el-collapse-item title="request_headers（白名单）" name="request_headers">
                  <pre v-if="!isEmptyJson(detail?.request_headers)" class="mono">{{ jsonText(detail?.request_headers) }}</pre>
                  <span v-else class="hint">无记录（只采集 UA 等白名单头）</span>
                </el-collapse-item>
                <el-collapse-item title="debug_payload" name="debug_payload">
                  <pre v-if="!isEmptyJson(detail?.debug_payload)" class="mono">{{ jsonText(detail?.debug_payload) }}</pre>
                  <span v-else class="hint">该密钥未开调试，或记录已过期</span>
                </el-collapse-item>
              </el-collapse>
            </section>
          </div>
        </template>
        <ErrorState v-else-if="detailError" title="详情加载失败" :message="detailError" @retry="retryDetail" />
        <EmptyState v-else-if="!detailLoading" title="无详情" />
      </div>
    </el-drawer>

    <!-- 清理旧日志弹窗 -->
    <el-dialog v-model="cleanupVisible" title="清理旧日志" class="dlg" :close-on-click-modal="false">
      <div class="card-subtle hint cleanup-desc">
        日志按 30 天一个分区存储。清理只能整分区删除，不会动未到期的分区，系统也不会自动清理。
        建议先预览要删的分区，确认后再删除。
      </div>
      <div class="f-item mb-2">
        <span class="f-label">截止时间</span>
        <el-date-picker
          class="w-260"
          v-model="cleanupBefore"
          type="datetime"
          placeholder="选择分区截止时间"
          :clearable="false"
          :disabled-date="disableFutureDate"
          />
      </div>
      <div class="hint mb-3">
        实际截止时间会按分区边界向前对齐；独立配额计数不受影响。
      </div>

      <div v-if="cleanupPreviewDone">
        <el-descriptions v-if="cleanupEffectiveBefore" :column="2" border size="small" class="cleanup-summary">
          <el-descriptions-item label="实际生效截止">
            {{ fmtTime(cleanupEffectiveBefore) }}
          </el-descriptions-item>
          <el-descriptions-item label="待删分区">{{ cleanupPreview.length }} 个</el-descriptions-item>
          <el-descriptions-item label="待删明细行数">
            {{ fmtInt(cleanupSummary?.log_rows ?? 0) }}
          </el-descriptions-item>
          <el-descriptions-item label="待删聚合行数">{{ fmtInt(cleanupHourlyRows) }}</el-descriptions-item>
          <el-descriptions-item label="Token 合计">
            输入 {{ fmtTokens(cleanupSummary?.prompt_tokens ?? 0) }} · 输出
            {{ fmtTokens(cleanupSummary?.completion_tokens ?? 0) }}
          </el-descriptions-item>
          <el-descriptions-item label="成本合计">
            ¥ {{ fmtMoney(cleanupSummary?.cost_cny ?? '0') }} / $ {{ fmtMoney(cleanupSummary?.cost_usd ?? '0') }}
          </el-descriptions-item>
        </el-descriptions>
        <el-table v-if="cleanupPreview.length" :data="cleanupPreview" size="small" max-height="260">
          <el-table-column prop="name" label="分区" min-width="180" show-overflow-tooltip />
          <el-table-column label="时间范围" min-width="230">
            <template #default="{ row }">{{ fmtTime(row.from_ts) }} ~ {{ fmtTime(row.to_ts) }}</template>
          </el-table-column>
          <el-table-column label="大小" width="100" align="right">
            <template #default="{ row }">{{ fmtBytes(row.size_bytes) }}</template>
          </el-table-column>
          <el-table-column label="行数" width="110" align="right">
            <template #default="{ row }">{{ fmtInt(row.row_estimate) }}</template>
          </el-table-column>
        </el-table>
        <EmptyState v-else title="没有可清理的分区" />
      </div>

      <template #footer>
        <el-button @click="cleanupVisible = false">取消</el-button>
        <el-button type="primary" :loading="cleanupLoading" @click="runCleanupPreview">
          预览待删分区
        </el-button>
        <el-button
          v-if="cleanupPreview.length"
          type="danger"
          :loading="cleanupExecuting"
          @click="confirmCleanup"
        >
          删除 {{ cleanupPreview.length }} 个分区
        </el-button>
      </template>
    </el-dialog>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { ElMessage } from 'element-plus'
import { ArrowDown, Delete, Download, Filter, Refresh, Setting, Sort } from '@element-plus/icons-vue'
import dayjs from 'dayjs'
import { useRoute } from 'vue-router'
import { logApi, type LogListQuery } from '@/api'
import { errMsg } from '@/api/http'
import type { CleanupSummary, LogItem, PartitionInfo } from '@/api/types'
import { PROTOCOL_IN_LABELS, RANGE_PRESET_LABELS, statusType } from '@/utils/consts'
import { downloadBlob } from '@/utils/download'
import { fmtBytes, fmtDur, fmtInt, fmtLogTime, fmtMoney, fmtTime, fmtTokens } from '@/utils/format'
import { confirmDanger } from '@/utils/confirm'
import { copyText } from '@/utils/clipboard'
import ErrorState from '@/components/common/ErrorState.vue'
import EmptyState from '@/components/common/EmptyState.vue'
import ListViewToggle from '@/components/common/ListViewToggle.vue'
import TablePager from '@/components/common/TablePager.vue'
import HelpTip from '@/components/common/HelpTip.vue'
import SkeletonBlock from '@/components/common/SkeletonBlock.vue'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { useListView } from '@/composables/useListView'
import { STATUS_GROUP_OPTIONS, useUsageFilters, type TriState } from '@/composables/useUsageFilters'
import { useUsageOptions } from '@/composables/useUsageOptions'
import { usePersistedColumns } from '@/composables/usePersistedColumns'

// —— 路由（筛选同步到 URL query）——
const route = useRoute()

// —— 筛选状态：与「用量统计」段共享（时间/模型/密钥/上游/结果/流式/降级）——
const {
  range,
  rangePreset,
  model,
  keyId,
  upstreamId,
  statusGroup,
  streamOpt,
  degradedOpt,
  refreshRollingRange,
  syncUrl,
  activeCount,
  tick,
  rollingTick,
  resetNonce,
  logFilterCount,
  applyPreset,
  resetSharedFilters,
} = useUsageFilters()
const { keys, upstreams, ensureLoaded } = useUsageOptions()

// —— 日志段专属条件 ——
const requestId = ref('')
const statusStr = ref('')
/** 日志专属条件数（共享条件在页面顶部统一计数） */
const advancedFilterCount = computed(
  () => [statusStr.value, requestId.value].filter((v) => v !== '').length,
)
/** 快捷筛选「更多」浮层 */
const quickMoreOpen = ref(false)
/** 日志区实际生效的条件总数（共享 + 专属） */
const activeLogFilterCount = computed(() => activeCount.value + advancedFilterCount.value)
// 顶部筛选条的「重置」与条件数需要覆盖日志专属条件
watch(advancedFilterCount, (n) => (logFilterCount.value = n), { immediate: true })
onBeforeUnmount(() => {
  logFilterCount.value = 0
  window.removeEventListener('resize', onWindowResize)
})

/** 移动端筛选摘要：一行说清当前条件，避免只剩一个光秃秃的「筛选」按钮 */
const activeSummary = computed(() => {
  const parts = [RANGE_PRESET_LABELS[rangePreset.value] ?? '自定义区间']
  // 先放结果，再放模型：窄屏截断时仍能看到最关键的筛选状态
  const status = STATUS_GROUP_OPTIONS.find((o) => o.value === statusGroup.value)
  if (status) parts.push(status.label)
  if (model.value) parts.push(model.value)
  const key = keys.value.find((k) => k.id === keyId.value)
  if (key) parts.push(key.name || key.prefix)
  const upstream = upstreams.value.find((u) => u.id === upstreamId.value)
  if (upstream) parts.push(upstream.name)
  if (streamOpt.value) parts.push(streamOpt.value === 'true' ? '流式' : '非流式')
  if (degradedOpt.value) parts.push(degradedOpt.value === 'true' ? '已降级' : '未降级')
  if (statusStr.value) parts.push(`HTTP ${statusStr.value}`)
  if (requestId.value) parts.push(`#${requestId.value.slice(-8)}`)
  return parts.join(' · ')
})

/** 结果统计：分页模式看总数，游标模式只能报已加载条数 */
const resultCountLabel = computed(() =>
  cursorMode.value ? `已加载 ${fmtInt(cursorRows.value.length)} 条` : `共 ${fmtInt(total.value)} 条`,
)

// —— 列表状态 ——
const rows = ref<LogItem[]>([])
/** 表格/卡片当前数据：页码模式 rows，游标模式 cursorRows */
const displayRows = computed(() => (cursorMode.value ? cursorRows.value : rows.value))
const total = ref(0)
const currentPage = ref(1)
const pageSize = ref(20)
const loading = ref(false)
/** 首屏（尚无任何行）加载：用骨架行代替整表遮罩 */
const firstLoad = computed(() => loading.value && displayRows.value.length === 0)
const listError = ref('')
/** 响应式：手机端用卡片列表，平板（≤1280）隐藏低优先列 */
const { isMobile, isCompact, isTablet } = useBreakpoint()

// —— 表体高度：视口高 - 固定占用（顶栏 + 页头 + 筛选条 + 段头 + 表头 + 分页）——
/** 顶栏高度取自设计变量，改布局不用再改这里的魔法数字 */
function cssPxVar(name: string, fallback: number): number {
  try {
    const raw = getComputedStyle(document.documentElement).getPropertyValue(name)
    const n = Number.parseFloat(raw)
    return Number.isFinite(n) ? n : fallback
  } catch {
    return fallback
  }
}
/** 表体之外的固定占用（页头/筛选条/段头/表头/分页等），顶栏单独算 */
const LOG_TABLE_CHROME_PX = 244
/** 小屏安全下限：再矮也不把表格压成两三行 */
const LOG_TABLE_MIN_PX = 340
const viewportH = ref(typeof window === 'undefined' ? 900 : window.innerHeight)
/** el-table 的 max-height（px）：随视口高度自适应，同时保证不低于下限 */
const tableMaxHeight = computed(() => {
  const chrome = cssPxVar('--nx-header-h', 56) + LOG_TABLE_CHROME_PX
  return Math.max(LOG_TABLE_MIN_PX, viewportH.value - chrome)
})
function onWindowResize() {
  viewportH.value = window.innerHeight
}
const { viewMode: listView, isList: showList } = useListView('logs')

// —— 桌面表格列显隐（时间/模型/状态/操作固定） ——
type LogColKey = 'key' | 'upstream' | 'latency' | 'tokens' | 'cost'
const LOG_COLUMNS: { key: LogColKey; label: string }[] = [
  { key: 'key', label: 'Key' },
  { key: 'upstream', label: '上游 / 协议' },
  { key: 'latency', label: '延迟' },
  { key: 'tokens', label: 'Token' },
  { key: 'cost', label: '成本' },
]
const { columns: logCols, reset: resetLogCols } = usePersistedColumns<LogColKey>({
  storageKey: 'nextapi.usage.logCols',
  valid: LOG_COLUMNS.map((c) => c.key),
  defaultKeys: () => LOG_COLUMNS.map((c) => c.key),
  alwaysPersist: true,
})
function hasLogCol(key: LogColKey): boolean {
  return logCols.value.includes(key)
}

function tsToIso(d: Date): string {
  return dayjs(d).toISOString()
}

function triToBool(v: TriState): boolean | undefined {
  if (v === 'true') return true
  if (v === 'false') return false
  return undefined
}

function buildFilterQuery(): LogListQuery {
  const q: LogListQuery = {}
  if (range.value) {
    q.from_ts = tsToIso(range.value[0])
    q.to_ts = tsToIso(range.value[1])
  } else {
    q.all = true
  }
  if (keyId.value) q.key_id = keyId.value
  if (upstreamId.value) q.upstream_id = upstreamId.value
  const m = model.value.trim()
  if (m) q.model = m
  if (statusGroup.value) q.status_group = statusGroup.value as NonNullable<LogListQuery['status_group']>
  const rid = requestId.value.trim()
  if (rid) q.request_id = rid
  if (statusStr.value !== '') {
    const n = Number(statusStr.value)
    if (Number.isFinite(n)) q.status = n
  }
  const stream = triToBool(streamOpt.value)
  if (stream !== undefined) q.stream = stream
  const degraded = triToBool(degradedOpt.value)
  if (degraded !== undefined) q.degraded = degraded
  return q
}

function buildQuery(): LogListQuery {
  return { ...buildFilterQuery(), page: currentPage.value, page_size: pageSize.value }
}

let suppressPageEvent = false

// 请求序号：旧响应到达时丢弃，防乱序覆盖新条件的结果
let loadSeq = 0

async function loadLogs() {
  // 滚动区间（今日/近 N 天）在每次查询前推进到 now；broadcast=false 由本次加载负责刷新。
  refreshRollingRange(false)
  const seq = ++loadSeq
  loading.value = true
  try {
    const resp = await logApi.list(buildQuery())
    if (seq !== loadSeq) return
    rows.value = resp.items
    total.value = resp.total ?? 0
    listError.value = ''
    lastLoadedAt.value = new Date().toISOString()
  } catch (e) {
    if (seq !== loadSeq) return
    // 保留上次成功的数据，只给出失败提示（空态由模板按 displayRows 判断）
    listError.value = errMsg(e)
  } finally {
    if (seq === loadSeq) loading.value = false
  }
}

/** 游标模式：加载首页（不带 cursor），重置已加载列表 */
async function loadCursorFirstPage() {
  refreshRollingRange(false)
  const seq = ++loadSeq
  cursorLoading.value = true
  try {
    const resp = await logApi.list({ ...buildFilterQuery(), page_size: pageSize.value })
    if (seq !== loadSeq) return
    cursorRows.value = resp.items.slice(0, CURSOR_MAX_ROWS)
    cursorNext.value =
      resp.items.length > CURSOR_MAX_ROWS ? null : (resp.next_cursor ?? null)
    cursorCapped.value = resp.items.length > CURSOR_MAX_ROWS
    listError.value = ''
    lastLoadedAt.value = new Date().toISOString()
  } catch (e) {
    if (seq !== loadSeq) return
    listError.value = errMsg(e)
  } finally {
    if (seq === loadSeq) cursorLoading.value = false
  }
}

/** 游标模式：追加下一页（keyset 续页，深页不退化） */
async function loadMoreCursor() {
  const cur = cursorNext.value
  if (!cur || cursorLoading.value) return
  const seq = loadSeq
  cursorLoading.value = true
  try {
    const resp = await logApi.list({
      ...buildFilterQuery(),
      page_size: pageSize.value,
      cursor: cur,
    })
    if (seq !== loadSeq) return
    const merged = [...cursorRows.value, ...resp.items]
    if (merged.length > CURSOR_MAX_ROWS) {
      cursorRows.value = merged.slice(0, CURSOR_MAX_ROWS)
      cursorNext.value = null
      cursorCapped.value = true
    } else {
      cursorRows.value = merged
      cursorNext.value = resp.next_cursor ?? null
    }
  } catch (e) {
    if (seq !== loadSeq) return
    ElMessage.error(errMsg(e))
  } finally {
    cursorLoading.value = false
  }
}

/** 「更多」菜单：只留低频的清理旧日志（连续浏览开关已放到工具栏直连按钮） */
function onLogMoreCommand(command: string) {
  if (command === 'cleanup') openCleanup()
}

/** 切换连续浏览（游标）与页码模式；由工具栏开关直接调用 */
function toggleCursorMode() {
  cursorMode.value = !cursorMode.value
  cursorCapped.value = false
  if (cursorMode.value) {
    syncQueryToUrl()
    loadCursorFirstPage()
  } else {
    loadLogs()
  }
}

/** 程序化重置页码（避免触发 pagination 的 current-change 二次加载） */
function resetPage() {
  suppressPageEvent = true
  currentPage.value = 1
  suppressPageEvent = false
}

/** 仅「查询」动作与分页变化时把当前筛选写入 URL query */
/** URL 同步：共享键由 useUsageFilters 合并写入，这里只附加日志段专属键 */
function syncQueryToUrl() {
  // 分页/筛选写入 URL 前也推进滚动区间，保证分享出去的结束时间不会停在上次操作。
  refreshRollingRange(false)
  const f = buildFilterQuery()
  syncUrl({
    request_id: f.request_id,
    status: f.status,
    page: currentPage.value,
    page_size: pageSize.value,
  })
}

/** 应用日志专属条件：回到第一页并只重载日志段 */
function applyLocalFilters() {
  resetPage()
  syncQueryToUrl()
  if (cursorMode.value) loadCursorFirstPage()
  else loadLogs()
}

/** 「更多」浮层里的应用：只应用日志专属条件，不触发统计段重载 */
function applyQuickFilters() {
  quickMoreOpen.value = false
  applyLocalFilters()
}

function resetLogFilters() {
  quickMoreOpen.value = false
  requestId.value = ''
  statusStr.value = ''
  applyLocalFilters()
}

/** 空态「清空筛选」：共享条件与日志专属条件一起清空（共享条件变化后自动重载） */
function resetAllFilters() {
  resetSharedFilters()
  quickMoreOpen.value = false
  requestId.value = ''
  statusStr.value = ''
}

// 全局「重置」：同步清空日志专属条件（共享广播会负责重载）
watch(resetNonce, () => {
  requestId.value = ''
  statusStr.value = ''
})

function onPageChange() {
  if (suppressPageEvent) return
  syncQueryToUrl()
  loadLogs()
}

function onSizeChange() {
  resetPage()
  syncQueryToUrl()
  loadLogs()
}

// —— URL query 同步辅助 ——
function qv(key: string): string {
  const v = route.query[key]
  if (Array.isArray(v)) return v[0] ?? ''
  return v ?? ''
}

/** 挂载时恢复日志段专属键（共享键由 useUsageFilters 统一恢复） */
function restoreFromQuery() {
  requestId.value = qv('request_id')
  const status = qv('status')
  statusStr.value = /^\d+$/.test(status) ? status : ''

  const page = Number.parseInt(qv('page'), 10)
  if (Number.isFinite(page) && page > 0) currentPage.value = Math.min(page, 100_000)
  const size = Number.parseInt(qv('page_size'), 10)
  if ([20, 50, 100].includes(size)) pageSize.value = size
}

/** 共享筛选变化（任一段改动）→ 回到第 1 页并重载本段 */
let lastTick = tick.value
watch(tick, () => {
  if (tick.value === lastTick) return
  lastTick = tick.value
  resetPage()
  syncQueryToUrl()
  if (cursorMode.value) loadCursorFirstPage()
  else loadLogs()
})

/** 滚动区间推进（今日每分钟 / 切回页面）→ 保留当前页重载，不把分页打回第 1 页 */
let lastRollingTick = rollingTick.value
watch(rollingTick, () => {
  if (rollingTick.value === lastRollingTick) return
  lastRollingTick = rollingTick.value
  syncQueryToUrl()
  if (cursorMode.value) loadCursorFirstPage()
  else loadLogs()
})

onMounted(() => {
  // 顶部筛选条已统一加载并提示失败，这里只保证「更多」下拉可用
  ensureLoaded().catch(() => {})
  window.addEventListener('resize', onWindowResize, { passive: true })
  onWindowResize()
  restoreFromQuery()
  if (cursorMode.value) loadCursorFirstPage()
  else loadLogs()
})

// —— 展示辅助 ——
function keyText(row?: LogItem | null): string {
  if (!row) return '-'
  const parts = [row.key_prefix, row.key_name].filter(Boolean)
  return parts.length ? parts.join(' · ') : '-'
}

function protoLabel(v?: string | null): string {
  if (!v) return '-'
  return PROTOCOL_IN_LABELS[v] ?? v
}

/** 转换方式：后端枚举 → 面向用户的说法（未知值原样回退，不静默丢掉） */
const CONVERT_MODE_LABELS: Record<string, string> = {
  none: '未发生转换',
  passthrough: '原样透传',
  convert: '协议转换',
  media_passthrough: '媒体原样透传',
  media_adapt: '媒体参数适配',
}

function convertLabel(v?: string | null): string {
  if (!v) return '-'
  return CONVERT_MODE_LABELS[v] ?? v
}

/** 是否真的做了转换（none / 透传类不显示「转换」标记，避免误读） */
function isConverted(v?: string | null): boolean {
  return v === 'convert' || v === 'media_adapt'
}

/** 计价来源：bound = 命中模型价格表；其它值原样回退 */
const PRICING_SOURCE_LABELS: Record<string, string> = {
  bound: '按模型价格表计价',
}

function pricingLabel(v?: string | null): string {
  if (!v) return '未计价'
  return PRICING_SOURCE_LABELS[v] ?? v
}

// —— 详情抽屉 ——
const detailVisible = ref(false)
const detailLoading = ref(false)
const detail = ref<LogItem | null>(null)
const detailError = ref('')
const detailRequestId = ref('')
const detailOpen = ref(['usage_raw'])

/** 响应式：≤768px 抽屉全宽、字段单列，桌面 60% / 双列 */
const drawerSize = computed(() => (isMobile.value ? '100%' : '60%'))
const descColumn = computed(() => (isMobile.value ? 1 : 2))

let detailSeq = 0
async function fetchDetail() {
  const rid = detailRequestId.value
  if (!rid) return
  const seq = ++detailSeq
  detailLoading.value = true
  detail.value = null
  detailError.value = ''
  try {
    const row = await logApi.detail(rid)
    if (seq !== detailSeq) return
    detail.value = row
  } catch (e) {
    if (seq !== detailSeq) return
    detailError.value = errMsg(e)
  } finally {
    if (seq === detailSeq) detailLoading.value = false
  }
}

function openDetail(row: LogItem) {
  detailVisible.value = true
  detailRequestId.value = row.request_id
  fetchDetail()
}

/**
 * 卡片键盘激活：Enter / Space 打开详情。
 * 只响应落在卡片自身的按键（event.target === currentTarget），
 * 卡片内的「详情」按钮等自有交互不会因为冒泡被重复触发。
 */
function openDetailByKey(e: KeyboardEvent, row: LogItem) {
  // 仅处理卡片自身获得焦点时的 Enter/Space：内部按钮/链接按键不能被 preventDefault 拦掉
  if (e.target !== e.currentTarget) return
  e.preventDefault()
  openDetail(row)
}

function retryDetail() {
  fetchDetail()
}

function copyRequestId(id: string) {
  if (!id) return
  void copyText(id, '已复制 request_id')
}

function isEmptyJson(v: unknown): boolean {
  if (v === null || v === undefined || v === '') return true
  if (Array.isArray(v)) return v.length === 0
  if (typeof v === 'object') return Object.keys(v).length === 0
  return false
}

function jsonText(v: unknown): string {
  if (isEmptyJson(v)) return ''
  try {
    return JSON.stringify(v, null, 2)
  } catch {
    return String(v)
  }
}

// —— CSV 导出 ——
const exporting = ref(false)

/** 导出文件名带筛选时间范围，避免多次导出互相覆盖 */
function csvFilename(): string {
  const fmt = 'YYYYMMDD-HHmm'
  if (!range.value) return 'usage_logs_all.csv'
  return `usage_logs_${dayjs(range.value[0]).format(fmt)}_${dayjs(range.value[1]).format(fmt)}.csv`
}

async function exportCsv() {
  refreshRollingRange(false)
  exporting.value = true
  try {
    const blob = await logApi.exportCsv(buildFilterQuery())
    const filename = csvFilename()
    downloadBlob(blob, filename)
    ElMessage.success(`已导出 ${filename}`)
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    exporting.value = false
  }
}

// —— 清理旧日志 ——
/** 最近一次列表加载完成时间（提示异步落库延迟） */
const lastLoadedAt = ref('')
/** 游标浏览模式（深页 keyset 分页）：与页码模式互斥 */
const cursorMode = ref(false)
const cursorRows = ref<LogItem[]>([])
const cursorNext = ref<string | null>(null)
const cursorLoading = ref(false)
/** 连续浏览单次上限，防止长时间追加导致 DOM/内存无界膨胀 */
const CURSOR_MAX_ROWS = 500
const cursorCapped = ref(false)

const cleanupVisible = ref(false)
const cleanupBefore = ref<Date | null>(null)
const cleanupLoading = ref(false)
const cleanupExecuting = ref(false)
const cleanupPreview = ref<PartitionInfo[]>([])
const cleanupPreviewDone = ref(false)
/** 实际生效截止（分区边界对齐） */
const cleanupEffectiveBefore = ref<string | null>(null)
/** dry-run 汇总（行数 / Token / 成本） */
const cleanupSummary = ref<CleanupSummary | null>(null)
const cleanupHourlyRows = ref(0)

/** 截止时间不能晚于当前时间：未来日期禁用（日历里直接点不动） */
function disableFutureDate(d: Date): boolean {
  return d.getTime() > Date.now()
}

function openCleanup() {
  cleanupBefore.value = null
  cleanupPreview.value = []
  cleanupPreviewDone.value = false
  cleanupEffectiveBefore.value = null
  cleanupSummary.value = null
  cleanupHourlyRows.value = 0
  cleanupVisible.value = true
}

async function runCleanupPreview() {
  if (!cleanupBefore.value) {
    ElMessage.warning('请先选择截止时间')
    return
  }
  // 手动输入也可能绕过 disabled-date，这里再兜一层
  if (cleanupBefore.value.getTime() > Date.now()) {
    ElMessage.warning('截止时间不能晚于当前时间')
    return
  }
  cleanupLoading.value = true
  try {
    const resp = await logApi.cleanup({ before: tsToIso(cleanupBefore.value), dry_run: true })
    cleanupPreview.value = resp.dropped
    cleanupEffectiveBefore.value = resp.effective_before ?? null
    cleanupSummary.value = resp.summary ?? null
    cleanupHourlyRows.value = resp.hourly_rows ?? 0
    cleanupPreviewDone.value = true
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    cleanupLoading.value = false
  }
}

async function confirmCleanup() {
  if (!cleanupBefore.value) return
  const rows = cleanupSummary.value?.log_rows
  const ok = await confirmDanger({
    title: '删除日志分区',
    message:
      `将删除 ${cleanupPreview.value.length} 个完整分区` +
      `${rows != null ? `（约 ${fmtInt(rows)} 行明细）` : ''}，` +
      '按分区边界整分区删除，明细与滚动聚合表同步清理，数据不可恢复；' +
      '独立配额计数不受影响。',
    confirmText: '确认删除',
  })
  if (!ok) return
  cleanupExecuting.value = true
  try {
    const resp = await logApi.cleanup({ before: tsToIso(cleanupBefore.value), dry_run: false })
    const n = resp.dropped.length
    const hourly = resp.hourly_rows ?? 0
    ElMessage.success(`已删除 ${n} 个分区 · 聚合表 ${hourly} 行`)
    cleanupVisible.value = false
    // 删除后当前页可能越界：回到第 1 页再刷新
    applyLocalFilters()
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    cleanupExecuting.value = false
  }
}
/** 供 /usage 页头「刷新全部」调用：保留当前页，兼容分页与游标两种模式 */
async function refresh() {
  refreshRollingRange(false)
  syncQueryToUrl()
  if (cursorMode.value) await loadCursorFirstPage()
  else await loadLogs()
}
defineExpose({ refresh })
</script>

<style scoped>

/* 日志专属条件：共享条件在页面顶部统一设置 */
.log-quick-filters {
  position: sticky;
  top: 0;
  z-index: 2;
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  flex-wrap: wrap;
  padding: var(--nx-space-2) 0;
  margin-bottom: var(--nx-space-3);
  background: var(--nx-canvas);
  border-bottom: 1px solid var(--nx-border-subtle);
}
.quick-label {
  color: var(--nx-text-3);
  font-size: var(--nx-font-small);
}
/* 连续浏览直连开关：开启时按钮转主色（type=primary）+ 加粗，一眼能看出当前模式 */
.quick-cursor.is-active {
  font-weight: 600;
}
.quick-filter-trigger {
  display: inline-flex;
  flex: none;
}
.quick-summary {
  display: none;
}
.quick-warning {
  color: var(--nx-warning);
  font-size: var(--nx-font-small);
  white-space: nowrap;
}
.quick-more-divider {
  height: 1px;
  margin: var(--nx-space-1) 0;
  background: var(--nx-border-subtle);
}
.quick-more {
  display: flex;
  flex-direction: column;
  gap: var(--nx-space-2);
}
.quick-more-title {
  font-weight: 600;
  color: var(--nx-text);
}
.quick-more-row {
  display: flex;
  gap: var(--nx-space-2);
}
.quick-more-row > * {
  flex: 1;
  min-width: 0;
}
.quick-more-actions {
  display: flex;
  justify-content: flex-end;
  gap: var(--nx-space-2);
  margin-top: var(--nx-space-1);
}
.quick-more-actions .el-button {
  margin-left: 0;
}
.quick-more .hint {
  margin: 0;
}
@media (max-width: 839px) {
  /* 手机上收成一行：筛选入口 + 条件摘要 + 连续浏览 + 刷新，吸顶也不占屏 */
  .log-quick-filters {
    position: sticky;
    flex-wrap: nowrap;
    gap: var(--nx-space-2);
    /* 按钮已是 40px 触控高度，纵向留 4px 即可保持吸顶条总高不涨 */
    padding: var(--nx-space-1) 0;
  }
  .log-quick-filters .el-button {
    flex: none;
    margin-left: 0;
    /* 工具栏是高频触控区：手机统一 40px 触控高度（--nx-touch），不再压回 36px */
    height: auto;
    min-height: var(--nx-touch);
  }
  .log-quick-filters .el-button.is-circle {
    width: var(--nx-touch);
    height: var(--nx-touch);
    min-height: var(--nx-touch);
  }
  /* 摘要已说明当前条件，标签让位给操作按钮（320px 下不再挤掉按钮） */
  .quick-label {
    display: none;
  }
  .quick-summary {
    display: block;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--nx-text-2);
    font-size: var(--nx-font-small);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
}
.stale-alert {
  margin-bottom: var(--nx-space-3);
}
.log-col-picker__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: var(--nx-space-2);
}
.log-col-picker :deep(.el-checkbox) {
  display: flex;
  margin-right: 0;
}

/* 首屏骨架：列宽比例贴近真实表格，避免数据到达时跳动 */
.log-skeleton {
  display: flex;
  flex-direction: column;
  gap: var(--nx-space-3);
  padding: var(--nx-space-3);
}

.log-skeleton-row {
  display: flex;
  align-items: center;
  gap: var(--nx-space-4);
}

.log-skeleton-card {
  display: flex;
  flex-direction: column;
  gap: var(--nx-space-2);
  padding: var(--nx-space-3);
  border: 1px solid var(--nx-card-border);
  border-radius: var(--nx-radius-md);
  background: var(--nx-card-bg);
}
.time-cell,
.model-cell {
  display: flex;
  flex-direction: column;
  gap: var(--nx-space-1);
  min-width: 0;
}
.time-main,
.model-main {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.time-rid {
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.proto-line {
  display: inline-flex;
  align-items: center;
  gap: var(--nx-space-1);
  flex-wrap: wrap;
}
.status-sub {
  margin-top: var(--nx-space-1);
  line-height: 1.3;
  white-space: normal;
}

/* 移动端日志卡片 */
.log-cards {
  display: flex;
  flex-direction: column;
  gap: var(--nx-space-2);
  min-height: 80px;
}
/* 日志卡片：与全站内容卡同一配方（1px 边框 + 极轻阴影 + 16px 圆角） */
.log-card {
  padding: var(--nx-space-3);
  border: 1px solid var(--nx-card-border);
  border-radius: var(--nx-radius-lg);
  background: var(--nx-card-bg);
  box-shadow: var(--nx-card-shadow);
}
.log-card-head,
.log-card-meta,
.log-card-foot {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  min-width: 0;
}
.log-card-head {
  margin-bottom: var(--nx-space-1);
}
.log-card-model {
  font-weight: 600;
  color: var(--nx-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.log-card-cost {
  color: var(--nx-text-2);
  font-size: var(--nx-font-caption);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.log-card-meta {
  flex-direction: column;
  align-items: flex-start;
  gap: var(--nx-space-1);
  font-size: var(--nx-font-caption);
}
/* 元信息行用全局 .meta-list / .meta-item 点分排布，这里只保留换行间距 */
.log-card-meta-row {
  gap: var(--nx-space-1) 0;
}
.log-card-foot {
  margin-top: var(--nx-space-2);
  font-size: var(--nx-font-caption);
}

.table-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--nx-space-1) var(--nx-space-2);
  margin-bottom: var(--nx-space-3);
  font-weight: 600;
  color: var(--nx-text);
}

.convert-tag {
  cursor: default;
}

.token-cell {
  display: flex;
  gap: var(--nx-space-2);
  font-size: var(--nx-font-caption);
  color: var(--nx-text);
}

.cost-cell {
  font-size: var(--nx-font-caption);
  line-height: 1.5;
  color: var(--nx-text);
}


.json-cards {
  margin-top: var(--nx-space-1);
  border-top: 0;
  border-bottom: 0;
}
.json-cards :deep(.el-collapse-item__header) {
  padding: var(--nx-space-2) 0;
  border-bottom: 1px solid var(--nx-border-subtle);
  background: transparent;
  color: var(--nx-text-2);
  font-size: var(--nx-font-small);
}
.json-cards :deep(.el-collapse-item__wrap) {
  border-bottom: 0;
  background: transparent;
}
.json-cards :deep(.el-collapse-item__content) {
  padding-bottom: var(--nx-space-3);
}

/* 详情抽屉：顶部 request_id 卡 + 分区卡片 */
.detail-stack {
  display: flex;
  flex-direction: column;
  gap: var(--nx-space-3);
}
.detail-head {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  padding: var(--nx-space-2) var(--nx-space-4);
  border: 1px solid var(--nx-card-border);
  border-radius: var(--nx-radius-lg);
  background: var(--nx-card-bg);
  box-shadow: var(--nx-card-shadow);
  flex-wrap: wrap;
}
.detail-head .rid {
  flex: 1;
  min-width: 0;
  font-size: var(--nx-font-caption);
  color: var(--nx-text-2);
  word-break: break-all;
}
.detail-card {
  padding: var(--nx-space-4);
  border: 1px solid var(--nx-card-border);
  border-radius: var(--nx-radius-lg);
  background: var(--nx-card-bg);
  box-shadow: var(--nx-card-shadow);
}
.detail-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--nx-space-2);
  margin-bottom: var(--nx-space-2);
}
.detail-card-head h3 {
  margin: 0;
  color: var(--nx-text);
  font-size: var(--nx-font-title);
  font-weight: 600;
  line-height: 1.4;
}

/* 分区内描述列表：去掉盒状单元格，改成标签 + 细分隔行 */
.detail-desc :deep(.el-descriptions__body) {
  background: transparent;
}
.detail-desc :deep(.el-descriptions__cell) {
  padding: var(--nx-space-2) 0;
  border-bottom: 1px solid var(--nx-border-subtle);
  vertical-align: top;
}
.detail-desc :deep(.el-descriptions__label) {
  width: 112px;
  color: var(--nx-text-3);
  font-weight: 500;
}
.detail-desc :deep(.el-descriptions__content) {
  color: var(--nx-text);
}
.detail-desc :deep(.el-descriptions__row:last-child .el-descriptions__cell) {
  border-bottom: 0;
}
.status-cell {
  display: inline-flex;
  align-items: center;
  gap: var(--nx-space-1);
}
.status-cell .has-error {
  cursor: help;
}
.help-icon {
  flex-shrink: 0;
  margin-left: var(--nx-space-1);
  color: var(--nx-text-3);
  font-size: var(--nx-font-small);
  vertical-align: -2px;
  cursor: help;
}

/* JSON 详情块：抽屉内自滚动，避免内外两层滚动条叠加 */
.json-cards pre {
  margin: 0;
  max-height: 320px;
  overflow: auto;
}

/* 详情错误块（区别于「无数据」空态；列表错误态用全局样式） */
.error-block {
  margin-top: var(--nx-space-3);
  padding: var(--nx-space-3);
  border: 1px solid var(--nx-danger-border);
  border-radius: var(--nx-radius);
  background: var(--nx-danger-soft);
  color: var(--nx-danger);
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, 'Liberation Mono', monospace;
  font-size: var(--nx-font-small);
  line-height: 1.6;
  word-break: break-all;
}

.cleanup-summary {
  margin-bottom: var(--nx-space-3);
}
/* 说明块复用全局 .card-subtle 配方，这里只负责与下方字段的间距 */
.cleanup-desc {
  margin-bottom: var(--nx-space-3);
}

/* 日志行/卡片整行进入详情；内部按钮阻止冒泡 */
.log-table :deep(.el-table__row) {
  cursor: pointer;
}
/* 表体高度由 :max-height 自适应（视口矮时不至于压成两行），再给一条最小高度兜底 */
.log-table :deep(.el-table__body-wrapper) {
  min-height: 180px;
}
.row-error {
  display: block;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--nx-danger);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
}
.log-card {
  cursor: pointer;
}
.log-card:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: 2px;
}
.log-card-error {
  margin-top: var(--nx-space-2);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--nx-danger);
  font-size: var(--nx-font-caption);
}

/* 数字列右对齐（对齐 M20 密度规范） */
.token-cell,
.cost-cell {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 1px;
  font-variant-numeric: tabular-nums;
}
.cost-cell > div {
  white-space: nowrap;
}

/* 表尾：分页与游标区与表格用细分隔线隔开（与统计段表尾一致） */
.pagination,
.cursor-foot {
  margin-top: var(--nx-space-3);
  padding-top: var(--nx-space-3);
  border-top: 1px solid var(--nx-border-subtle);
}


@media (max-width: 360px) {
  /* 超窄屏让长模型名换行，避免只剩 deepseek-v4.1-flash-1... */
  .log-card-model {
    overflow: visible;
    text-overflow: clip;
    white-space: normal;
    overflow-wrap: anywhere;
    line-height: 1.35;
  }
}
.section-title:focus {
  outline: none;
}
</style>
