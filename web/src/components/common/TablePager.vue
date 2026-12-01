<template>
  <div class="table-pager">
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
  margin-top: 16px;
}
@media (max-width: 839px) {
  .table-pager {
    justify-content: center;
    overflow-x: auto;
    padding-bottom: 2px;
  }
}
</style>