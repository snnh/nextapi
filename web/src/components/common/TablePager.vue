<template>
  <div class="table-pager">
    <div v-if="isMobile" class="pager-mobile-bar">
      <span class="pager-total">共 {{ fmtInt(total) }} 条</span>
      <el-select v-model="size" size="small" class="pager-size" aria-label="每页条数">
        <el-option v-for="s in pageSizes" :key="s" :label="`${s} 条/页`" :value="s" />
      </el-select>
    </div>
    <el-pagination
      v-model:current-page="page"
      v-model:page-size="size"
      :total="total"
      :page-sizes="pageSizes"
      :layout="pagerLayout"
      :small="isMobile"
      :pager-count="isMobile ? 5 : 7"
      aria-label="分页"
      background
    />
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { fmtInt } from '@/utils/format'

const props = withDefaults(
  defineProps<{
    page: number
    size: number
    total: number
    pageSizes?: number[]
    layout?: string
    /**
     * 每页条数变化时是否自动回到第 1 页。
     * 调用方若已在 update:size 中自行复位并重新加载，传 false 避免重复请求。
     */
    resetPageOnSizeChange?: boolean
  }>(),
  {
    pageSizes: () => [10, 20, 50, 100],
    layout: 'total, sizes, prev, pager, next, jumper',
    resetPageOnSizeChange: true,
  },
)

const emit = defineEmits<{
  'update:page': [value: number]
  'update:size': [value: number]
}>()

const { isMobile } = useBreakpoint()
const pagerLayout = computed(() =>
  isMobile.value ? 'prev, pager, next' : props.layout,
)

const page = computed({
  get: () => props.page,
  set: (value: number) => emit('update:page', value),
})
const size = computed({
  get: () => props.size,
  // 改变每页条数后回到第 1 页，避免停留在超出新总页数的空页
  set: (value: number) => {
    emit('update:size', value)
    if (props.resetPageOnSizeChange && props.page !== 1) emit('update:page', 1)
  },
})
</script>

<style scoped>
.table-pager {
  display: flex;
  justify-content: flex-end;
  margin-top: var(--nx-space-4);
}
@media (max-width: 839px) {
  .table-pager {
    flex-direction: column;
    align-items: stretch;
    justify-content: center;
    gap: var(--nx-space-2);
    overflow-x: auto;
    padding-bottom: 2px;
  }
  /* 手机分页触控目标统一 ≥40px */
  .table-pager :deep(.el-pager li),
  .table-pager :deep(.btn-prev),
  .table-pager :deep(.btn-next) {
    min-width: var(--nx-touch);
    height: var(--nx-touch);
    line-height: var(--nx-touch);
  }
  .pager-mobile-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--nx-space-2);
  }
  .pager-total {
    color: var(--nx-text-3);
    font-size: var(--nx-font-caption);
    font-variant-numeric: tabular-nums;
  }
  .pager-size {
    width: 108px;
  }
  .pager-size :deep(.el-select__wrapper) {
    min-height: var(--nx-touch);
  }
}
</style>