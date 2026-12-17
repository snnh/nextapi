<template>
  <div class="view-toggle" role="group" aria-label="列表展示方式">
    <button
      type="button"
      class="view-toggle__btn"
      :class="{ 'is-active': modelValue === 'card' }"
      :aria-pressed="modelValue === 'card'"
      aria-label="卡片视图"
      title="卡片视图"
      @click="select('card')"
    >
      <el-icon><Grid /></el-icon>
    </button>
    <button
      type="button"
      class="view-toggle__btn"
      :class="{ 'is-active': modelValue === 'list' }"
      :aria-pressed="modelValue === 'list'"
      aria-label="列表视图"
      title="列表视图"
      @click="select('list')"
    >
      <el-icon><List /></el-icon>
    </button>
  </div>
</template>

<script setup lang="ts">
import { Grid, List } from '@element-plus/icons-vue'
import type { ListViewMode } from '@/composables/useListView'

const modelValue = defineModel<ListViewMode>({ required: true })

function select(mode: ListViewMode) {
  if (modelValue.value !== mode) modelValue.value = mode
}
</script>

<style scoped>
.view-toggle {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 2px;
  height: var(--el-component-size);
  padding: 3px;
  border: 1px solid var(--nx-border-control);
  border-radius: var(--nx-radius-md);
  background: var(--nx-inset);
}

.view-toggle__btn {
  display: grid;
  place-items: center;
  width: 30px;
  height: 100%;
  padding: 0;
  border: 0;
  border-radius: var(--nx-radius-sm);
  background: transparent;
  color: var(--nx-text-3);
  font-size: 16px;
  cursor: pointer;
  transition:
    background-color var(--nx-dur-fast) var(--nx-ease),
    color var(--nx-dur-fast) var(--nx-ease),
    box-shadow var(--nx-dur-fast) var(--nx-ease);
}

.view-toggle__btn:hover {
  color: var(--nx-text);
  background: var(--nx-hover);
}

.view-toggle__btn.is-active {
  background: var(--nx-surface);
  color: var(--nx-accent);
  box-shadow: var(--nx-shadow-card);
}

.view-toggle__btn:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: 1px;
}

@media (max-width: 839px) {
  .view-toggle {
    height: auto;
    padding: 2px;
    margin-left: auto;
  }
  .view-toggle__btn {
    width: var(--nx-touch);
    height: var(--nx-touch);
  }
}
</style>