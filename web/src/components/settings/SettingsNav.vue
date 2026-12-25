<template>
  <nav class="settings-nav" :class="{ 'is-wide': isWide }" aria-label="设置分类">
    <section v-for="g in groups" :key="g.id" class="set-group">
      <div v-if="!isWide && g.id" class="set-group-title">{{ groupLabel(g.id) }}</div>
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

const GROUP_LABELS: Record<string, string> = {
  config: '基础配置',
  ops: '运维',
  system: '系统',
}
function groupLabel(id: string): string {
  return GROUP_LABELS[id] ?? id
}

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
  gap: var(--nx-space-4);
  min-width: 0;
}

.set-group {
  min-width: 0;
}

.set-group-title {
  margin: 0 0 var(--nx-space-2);
  padding-inline: var(--nx-space-1);
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  font-weight: 600;
  letter-spacing: 0.04em;
}

/* 分类列表 = 内容卡：1px 边界 + 极轻投影 + 16px 圆角 */
.set-group-list {
  overflow: hidden;
  border: 1px solid var(--nx-card-border);
  border-radius: var(--nx-card-radius);
  background: var(--nx-card-bg);
  box-shadow: var(--nx-card-shadow);
}

.set-row {
  display: flex;
  align-items: center;
  gap: var(--nx-space-3);
  width: 100%;
  min-height: 64px;
  padding: var(--nx-space-3);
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
  border-radius: var(--nx-radius-md);
  font-size: var(--nx-font-lg);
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
  gap: var(--nx-space-1);
  max-width: 45%;
}

.set-status {
  display: inline-flex;
  align-items: center;
  gap: var(--nx-space-1);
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
.set-status.tone-neutral {
  color: var(--nx-text-3);
  background: transparent;
}
.set-status.tone-neutral::before {
  display: none;
}

.set-arrow {
  flex: none;
  color: var(--nx-text-3);
  font-size: var(--nx-font-title);
}

/* 宽屏侧栏：分组收进一张粘性卡片，行更紧凑 */
.settings-nav.is-wide {
  position: sticky;
  top: var(--nx-space-4);
  gap: var(--nx-space-2);
  padding: var(--nx-space-2);
  border: 1px solid var(--nx-card-border);
  border-radius: var(--nx-card-radius);
  background: var(--nx-card-bg);
  box-shadow: var(--nx-card-shadow);
}

.is-wide .set-group + .set-group {
  padding-top: var(--nx-space-2);
  border-top: 1px solid var(--nx-border-subtle);
}

.is-wide .set-group-list {
  border: 0;
  border-radius: 0;
  background: transparent;
}

.is-wide .set-row {
  min-height: 58px;
  gap: var(--nx-space-2);
  padding: var(--nx-space-2);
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
  border-radius: var(--nx-radius-md);
  font-size: var(--nx-font-title);
}

.is-wide .set-desc {
  font-size: var(--nx-font-caption);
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
    gap: var(--nx-space-3);
  }
  .set-row {
    min-height: 68px;
    padding: var(--nx-space-3);
  }
  .set-icon {
    width: var(--nx-touch);
    height: var(--nx-touch);
  }
  .set-title {
    font-size: var(--nx-font-title);
  }
}
</style>