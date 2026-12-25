<template>
  <el-popover
    trigger="click"
    placement="top"
    :width="width"
    :content="content"
  >
    <template #reference>
      <button
        type="button"
        class="help-tip"
        :class="{ 'is-icon': !$slots.default }"
        :aria-label="ariaLabel || `说明：${content}`"
      >
        <slot>
          <el-icon class="help-tip-icon"><QuestionFilled /></el-icon>
        </slot>
      </button>
    </template>
  </el-popover>
</template>

<script setup lang="ts">
// 可点击 / 可聚焦的口径说明触发器：替代只能 hover 的图标 tooltip，键盘与触屏都能打开
import { QuestionFilled } from '@element-plus/icons-vue'

withDefaults(
  defineProps<{
    content: string
    ariaLabel?: string
    width?: number | string
  }>(),
  { width: 320 },
)

// 无默认插槽 = 纯图标触发，保证足够的触控命中区
defineSlots<{ default?: () => unknown }>()
</script>

<style scoped>
.help-tip {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  margin: 0;
  padding: 0;
  border: 0;
  border-radius: 4px;
  background: none;
  color: inherit;
  font: inherit;
  line-height: inherit;
  cursor: help;
}
.help-tip:hover {
  color: var(--nx-accent);
}
.help-tip:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: 2px;
}
.help-tip.is-icon {
  min-width: 32px;
  min-height: 32px;
  border-radius: 50%;
}
.help-tip-icon {
  font-size: max(13px, var(--nx-font-body));
  color: var(--nx-text-3);
}
@media (max-width: 839px) {
  .help-tip.is-icon {
    min-width: 40px;
    min-height: 40px;
  }
  /* 带文字标签的说明触发器同样保证 40px 触控高度 */
  .help-tip:not(.is-icon) {
    min-height: var(--nx-touch);
    padding-block: 8px;
  }
}
.help-tip:hover .help-tip-icon {
  color: var(--nx-accent);
}
</style>
