<template>
  <div v-if="items.length" class="context-bar" role="region" aria-label="当前筛选">
    <el-icon class="context-icon" aria-hidden="true"><Filter /></el-icon>
    <span class="context-lead">当前筛选</span>
    <span v-for="it in items" :key="it.key" class="context-chip">
      <span class="context-chip-text">
        {{ it.label }}
        <b class="mono" :title="it.value">{{ it.value }}</b>
      </span>
      <button
        type="button"
        class="context-chip-close"
        :aria-label="`清除${it.label}筛选`"
        :title="`清除${it.label}筛选`"
        @click="emit('clear', it.key)"
      >
        <el-icon><Close /></el-icon>
      </button>
    </span>
    <span class="spacer" />
    <div v-if="$slots.default" class="context-actions">
      <slot />
    </div>
  </div>
</template>

<script setup lang="ts">
// 跨子页联动上下文：从其他模型面板带入的模型 / 上游筛选条件。
// 每个 chip 可单独清除，避免用户为了去掉一个条件而清空整个搜索框。
import { Close, Filter } from '@element-plus/icons-vue'

export interface ContextBarItem {
  key: string
  label: string
  value: string
}

defineProps<{
  items: ContextBarItem[]
}>()

const emit = defineEmits<{
  (e: 'clear', key: string): void
}>()

defineSlots<{ default?: () => unknown }>()
</script>

<style scoped>
.context-bar {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  flex-wrap: wrap;
  margin-bottom: var(--nx-space-4);
  padding: 8px 12px;
  border: 1px solid var(--nx-border-subtle);
  border-radius: var(--nx-radius-md);
  background: var(--nx-subtle);
  color: var(--nx-text-2);
  font-size: var(--nx-font-small);
  line-height: 1.4;
}
.context-icon {
  flex: none;
  color: var(--nx-accent-hover);
  font-size: var(--nx-font-body);
}
.context-lead {
  flex: none;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
}
.context-chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  max-width: 100%;
  min-width: 0;
  padding: 2px 2px 2px 10px;
  border: 1px solid var(--nx-accent-200);
  border-radius: var(--nx-radius-round);
  background: var(--nx-accent-soft);
  color: var(--nx-accent-hover);
  font-size: var(--nx-font-small);
  font-weight: 500;
}
.context-chip-text {
  display: inline-flex;
  align-items: baseline;
  gap: 4px;
  min-width: 0;
}
.context-chip-text b {
  overflow: hidden;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.context-chip-close {
  display: inline-grid;
  place-items: center;
  flex: none;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 0;
  border-radius: 50%;
  background: transparent;
  color: inherit;
  font-size: max(12px, var(--nx-font-caption));
  cursor: pointer;
  opacity: 0.72;
  transition: background-color var(--nx-dur-fast) var(--nx-ease),
    opacity var(--nx-dur-fast) var(--nx-ease);
}
.context-chip-close:hover {
  background: var(--nx-accent-100);
  opacity: 1;
}
.context-chip-close:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: 1px;
}
.context-actions {
  display: inline-flex;
  align-items: center;
  gap: var(--nx-space-2);
  flex-wrap: wrap;
}
@media (max-width: 599px) {
  .context-bar {
    padding: 8px 10px;
  }
  .context-actions {
    width: 100%;
  }
  .context-chip-close {
    width: var(--nx-touch);
    height: var(--nx-touch);
  }
}
</style>
