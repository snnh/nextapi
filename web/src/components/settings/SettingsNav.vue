<template>
  <nav class="settings-nav" :class="{ 'is-wide': isWide }" aria-label="设置分类">
    <section v-for="g in groups" :key="g.id" class="set-group">
      <div class="set-group-list">
        <button
          v-for="it in g.items"
          :key="it.key"
          type="button"
          class="set-row"
          :class="{ 'is-active': it.key === active }"
          :aria-current="it.key === active ? 'page' : undefined"
          @click="emit('select', it.key)"
        >
          <span class="set-icon" :class="`tone-${it.tone ?? 'neutral'}`" aria-hidden="true">
            <el-icon><component :is="it.icon" /></el-icon>
          </span>
          <span class="set-copy">
            <span class="set-title">{{ it.label }}</span>
            <span v-if="it.desc" class="set-desc">{{ it.desc }}</span>
          </span>
          <span class="set-trailing">
            <span v-if="it.status" class="set-status" :class="`tone-${it.tone ?? 'neutral'}`">
              {{ it.status }}
            </span>
            <el-icon class="set-arrow" aria-hidden="true"><ArrowRight /></el-icon>
          </span>
        </button>
      </div>
    </section>
  </nav>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import type { Component } from 'vue'
import { ArrowRight } from '@element-plus/icons-vue'
import { useBreakpoint } from '@/composables/useBreakpoint'

export interface SettingsNavItem {
  key: string
  label: string
  icon: Component
  /** 一行说明，手机列表里作为副标题 */
  desc?: string
  /** 分组：config / ops / system */
  group?: string
  /** 行尾状态，如「已启用」「3 项」 */
  status?: string
  tone?: 'neutral' | 'success' | 'warning' | 'danger'
}

const props = defineProps<{
  items: SettingsNavItem[]
  active: string
}>()

const emit = defineEmits<{
  (e: 'select', key: string): void
}>()

const { isWide } = useBreakpoint()

const groups = computed(() => {
  const out: { id: string; items: SettingsNavItem[] }[] = []
  for (const it of props.items) {
    const id = it.group ?? ''
    const last = out[out.length - 1]
    if (last && last.id === id) last.items.push(it)
    else out.push({ id, items: [it] })
  }
  return out
})
</script>

<style scoped>
.settings-nav {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
}

.set-group {
  min-width: 0;
}

.set-group-list {
  overflow: hidden;
  border: 0;
  border-radius: 24px;
  background: var(--nx-surface);
  box-shadow: var(--nx-shadow-card);
}

.set-row {
  display: flex;
  align-items: center;
  gap: 12px;
  width: 100%;
  min-height: 64px;
  padding: 10px 14px;
  border: 0;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
  transition: background-color var(--nx-dur-fast) var(--nx-ease);
}

.set-row + .set-row {
  border-top: 1px solid var(--nx-border-subtle);
}

.set-row:hover {
  background: var(--nx-hover);
}

.set-row:active {
  background: var(--nx-accent-soft);
}

.set-row:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: -2px;
}

.set-row.is-active {
  background: var(--nx-accent-soft);
}

.set-icon {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  width: 36px;
  height: 36px;
  border-radius: 10px;
  font-size: 18px;
}

.tone-neutral {
  color: var(--nx-accent);
  background: var(--nx-accent-soft);
}
.tone-success {
  color: var(--nx-success);
  background: var(--nx-success-soft);
}
.tone-warning {
  color: var(--nx-warning);
  background: var(--nx-warning-soft);
}
.tone-danger {
  color: var(--nx-danger);
  background: var(--nx-danger-soft);
}

.set-copy {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.set-title {
  overflow: hidden;
  color: var(--nx-text);
  font-size: var(--nx-font-body);
  font-weight: 500;
  line-height: 1.35;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.set-desc {
  overflow: hidden;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.4;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.set-trailing {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 4px;
  max-width: 45%;
}

.set-status {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  overflow: hidden;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.3;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.set-status::before {
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: currentColor;
  content: '';
  flex: none;
}

.set-status.tone-success {
  color: var(--nx-success);
  background: transparent;
}
.set-status.tone-warning {
  color: var(--nx-warning);
  background: transparent;
}
.set-status.tone-danger {
  color: var(--nx-danger);
  background: transparent;
}
.set-status.tone-neutral::before {
  display: none;
}

.set-arrow {
  flex: none;
  color: var(--nx-text-disabled);
  font-size: var(--nx-font-title);
}

/* 宽屏侧栏：分组收进一张粘性卡片，行更紧凑 */
.settings-nav.is-wide {
  position: sticky;
  top: 16px;
  gap: 8px;
  padding: 10px;
  border: 0;
  border-radius: 24px;
  background: var(--nx-surface);
  box-shadow: var(--nx-shadow-card);
}

.is-wide .set-group + .set-group {
  padding-top: 8px;
  border-top: 1px solid var(--nx-border-subtle);
}

.is-wide .set-group-list {
  border: 0;
  border-radius: 0;
  background: transparent;
}

.is-wide .set-row {
  min-height: 58px;
  gap: 10px;
  padding: 8px 10px;
  border-radius: var(--nx-radius-md);
}

.is-wide .set-row + .set-row {
  border-top: 0;
}

.is-wide .set-row.is-active {
  box-shadow: none;
}

.is-wide .set-icon {
  width: 32px;
  height: 32px;
  border-radius: 9px;
  font-size: 16px;
}

.is-wide .set-desc {
  font-size: 11px;
}

.is-wide .set-arrow {
  display: none;
}

.is-wide .set-trailing {
  max-width: 42%;
}

/* 宽屏侧栏：常规状态省略，未保存/未启用等警示状态保留圆点提示 */
.is-wide .set-status {
  display: none;
}
.is-wide .set-status.tone-warning,
.is-wide .set-status.tone-danger {
  display: inline-flex;
  max-width: 88px;
}

@media (max-width: 599px) {
  .settings-nav {
    gap: 14px;
  }
  .set-row {
    min-height: 68px;
    padding: 11px 14px;
  }
  .set-icon {
    width: 38px;
    height: 38px;
  }
  .set-title {
    font-size: 15px;
  }
}
</style>