<template>
  <nav ref="root" class="nx-tabs" role="tablist" :aria-label="ariaLabel">
    <button
      v-for="(it, i) in items"
      :id="`${idPrefix}-tab-${it.key}`"
      :key="it.key"
      type="button"
      role="tab"
      class="nx-tab"
      :class="{ 'is-active': it.key === modelValue }"
      :aria-selected="it.key === modelValue"
      :aria-controls="panelPrefix ? `${panelPrefix}-${it.key}` : undefined"
      :tabindex="it.key === modelValue ? 0 : -1"
      :aria-label="it.badge && it.badgeTitle ? `${it.label}，${it.badgeTitle}` : it.label"
      @click="select(it.key)"
      @keydown="onKeydown($event, i)"
    >
      <el-icon v-if="it.icon" class="nx-tab-icon" aria-hidden="true">
        <component :is="it.icon" />
      </el-icon>
      <span class="nx-tab-label">
        <span class="nx-tab-label-full">{{ it.label }}</span>
        <span class="nx-tab-label-short" aria-hidden="true">{{ it.short || it.label }}</span>
      </span>
      <span v-if="it.badge" class="nx-tab-badge" :title="it.badgeTitle">{{ it.badge }}</span>
    </button>
  </nav>
</template>

<script setup lang="ts">
// 顶部分类页签：全宽分段导航（配方在 styles/index.css 的 .nx-tabs/.nx-tab）。
// 只负责语义、键盘导航与焦点管理；内容面板由页面用 v-show 保持状态。
import { nextTick, ref, type Component } from 'vue'

export interface PageTabItem {
  key: string
  label: string
  /** 手机窄屏短标签；不传则沿用完整标签 */
  short?: string
  icon?: Component
  badge?: number
  badgeTitle?: string
}

const props = withDefaults(
  defineProps<{
    items: PageTabItem[]
    modelValue: string
    ariaLabel?: string
    /** 页签按钮 id 前缀：`${idPrefix}-tab-${key}` */
    idPrefix?: string
    /** 面板 id 前缀：提供时会写入 aria-controls=`${panelPrefix}-${key}` */
    panelPrefix?: string
  }>(),
  { ariaLabel: '页面分类', idPrefix: 'nx', panelPrefix: '' },
)

const emit = defineEmits<{
  'update:modelValue': [key: string]
  change: [key: string]
}>()

const root = ref<HTMLElement | null>(null)

function select(key: string) {
  if (key === props.modelValue) return
  emit('update:modelValue', key)
  emit('change', key)
}

function onKeydown(e: KeyboardEvent, index: number) {
  const len = props.items.length
  if (!len) return
  let next = -1
  if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (index + 1) % len
  else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = (index - 1 + len) % len
  else if (e.key === 'Home') next = 0
  else if (e.key === 'End') next = len - 1
  if (next < 0) return
  e.preventDefault()
  const key = props.items[next].key
  select(key)
  nextTick(() => {
    root.value
      ?.querySelector<HTMLElement>(`#${CSS.escape(`${props.idPrefix}-tab-${key}`)}`)
      ?.focus()
  })
}
</script>
