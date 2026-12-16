<template>
  <el-tooltip :content="copied ? '已复制' : label" placement="top">
    <el-button
      class="copy-button"
      link
      :icon="copied ? Check : CopyDocument"
      :aria-label="copied ? '已复制' : label"
      @click.stop="onCopy"
    />
  </el-tooltip>
  <!-- 复制反馈播报：图标按钮只换图标 + tooltip，读屏感知不到，这里用 live region 补一句 -->
  <span class="sr-only" role="status" aria-live="polite">{{ feedback }}</span>
</template>

<script setup lang="ts">
import { onBeforeUnmount, ref } from 'vue'
import { Check, CopyDocument } from '@element-plus/icons-vue'
import { ElMessage } from 'element-plus'
import { copyText } from '@/utils/clipboard'

const props = withDefaults(
  defineProps<{
    text: string
    /** 无障碍与 tooltip 文案，例如「复制 request_id」 */
    label?: string
  }>(),
  { label: '复制' },
)

const copied = ref(false)
const feedback = ref('')
let timer: number | undefined

function resetSoon() {
  if (timer) window.clearTimeout(timer)
  timer = window.setTimeout(() => {
    copied.value = false
    feedback.value = ''
  }, 1500)
}

async function onCopy() {
  const ok = await copyText(props.text, '已复制', { toast: false })
  if (!ok) {
    copied.value = false
    feedback.value = `${props.label}失败，请手动复制`
    ElMessage.error('复制失败，请手动复制')
    resetSoon()
    return
  }
  copied.value = true
  feedback.value = `${props.label}：已复制`
  resetSoon()
}

onBeforeUnmount(() => {
  if (timer) window.clearTimeout(timer)
})
</script>

<style scoped>
/* 仅读屏可见的播报文本（绝对定位，不影响父级 inline-flex 的间距） */
.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}
.copy-button {
  flex-shrink: 0;
  width: 28px;
  height: 28px;
  padding: 0;
  color: var(--nx-text-3);
  border-radius: var(--nx-radius-sm);
}
.copy-button:hover {
  color: var(--nx-text);
  background: var(--nx-hover);
}
@media (max-width: 839px) {
  .copy-button {
    width: 40px;
    height: 40px;
  }
}
</style>