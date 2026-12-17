<!--
  空态占位：
  文案本身在阅读顺序中（读屏可正常读到），但不默认挂 role="status"。
  原因：role="status" 是隐式 aria-live 区域，一页里出现多个空态（表格空态 +
  卡片空态、分组空态等）或在筛选/翻页时反复重建，会被连续播报，聒噪且难以打断。
  只有「空态本身就是用户操作的唯一反馈」处，才显式传 announce 让它主动播报。
-->
<template>
  <div class="empty-state" :role="announce ? 'status' : undefined">
    <el-icon class="empty-icon" aria-hidden="true"><component :is="icon" /></el-icon>
    <p class="empty-title">{{ title }}</p>
    <p v-if="description" class="empty-desc">{{ description }}</p>
    <div v-if="$slots.actions" class="empty-actions">
      <slot name="actions" />
    </div>
  </div>
</template>

<script setup lang="ts">
import { type Component } from 'vue'
import { Box } from '@element-plus/icons-vue'

withDefaults(
  defineProps<{
    title?: string
    description?: string
    icon?: Component
    /** true = 作为 live region 主动播报（仅在单个空态即用户操作反馈处开启） */
    announce?: boolean
  }>(),
  { title: '暂无数据', icon: Box, announce: false },
)
</script>

<style scoped>
.empty-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: var(--nx-space-7) var(--nx-space-4);
  text-align: center;
}
.empty-icon {
  font-size: 28px;
  color: var(--nx-text-placeholder);
}
.empty-title {
  margin: var(--nx-space-2) 0 0;
  color: var(--nx-text);
  font-size: var(--nx-font-title);
  font-weight: 600;
}
.empty-desc {
  margin: var(--nx-space-1) 0 0;
  max-width: 460px;
  color: var(--nx-text-3);
  font-size: var(--nx-font-small);
  line-height: 1.6;
}
.empty-actions {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
  justify-content: center;
  margin-top: var(--nx-space-3);
}
</style>