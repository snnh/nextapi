<template>
  <div class="appearance-panel">
    <p class="ap-sr-only" aria-live="polite">{{ liveSummary }}</p>

    <el-card shadow="never" class="section-card">
      <template #header>
        <div class="card-title"><span>主题</span></div>
      </template>

      <section class="ap-field">
        <div class="ap-field-head">
          <h3>主题模式</h3>
          <p>浅色、深色，或跟随系统外观自动切换。</p>
        </div>
        <div class="ap-options ap-options-3" role="group" aria-label="主题模式">
          <button
            v-for="o in THEME_OPTIONS"
            :key="o.value"
            type="button"
            class="ap-option"
            :class="{ 'is-active': mode === o.value }"
            :aria-pressed="mode === o.value"
            @click="setMode(o.value)"
          >
            <span class="ap-option-icon" aria-hidden="true">
              <el-icon><component :is="o.icon" /></el-icon>
            </span>
            <span class="ap-option-copy">
              <span class="ap-option-label">{{ o.label }}</span>
              <span class="ap-option-hint">{{ o.hint }}</span>
            </span>
            <el-icon v-if="mode === o.value" class="ap-option-check" aria-hidden="true">
              <Check />
            </el-icon>
          </button>
        </div>
      </section>

      <section class="ap-field">
        <div class="ap-field-head">
          <h3>主题色</h3>
          <p>同步调整按钮、激活态、焦点环与图表主色，并自动适配浅色 / 深色模式。</p>
        </div>
        <div class="ap-swatches" role="group" aria-label="主题色">
          <button
            v-for="o in ACCENT_OPTIONS"
            :key="o.value"
            type="button"
            class="ap-swatch-btn"
            :class="{ 'is-active': accent === o.value }"
            :aria-pressed="accent === o.value"
            :aria-label="`主题色：${o.label}`"
            @click="setAccentColor(o.value)"
          >
            <span class="ap-swatch" :class="`is-${o.value}`" aria-hidden="true">
              <el-icon v-if="accent === o.value"><Check /></el-icon>
            </span>
            <span class="ap-swatch-copy">
              <span class="ap-swatch-label">{{ o.label }}</span>
              <span class="ap-swatch-hint">{{ o.hint }}</span>
            </span>
          </button>
        </div>
      </section>
    </el-card>

    <el-card shadow="never" class="section-card">
      <template #header>
        <div class="card-title"><span>显示</span></div>
      </template>

      <section class="ap-field">
        <div class="ap-field-head">
          <h3>显示大小</h3>
          <p>只调整全站文字大小；间距、控件高度与表格行高仍由「界面密度」控制。</p>
        </div>
        <div class="ap-options ap-options-4" role="group" aria-label="显示大小">
          <button
            v-for="o in DISPLAY_SIZE_OPTIONS"
            :key="o.value"
            type="button"
            class="ap-option"
            :class="{ 'is-active': displaySize === o.value }"
            :aria-pressed="displaySize === o.value"
            @click="setDisplaySize(o.value)"
          >
            <span
              class="ap-size-glyph"
              :style="{ fontSize: `${Math.round(18 * o.scale)}px` }"
              aria-hidden="true"
            >
              Aa
            </span>
            <span class="ap-option-copy">
              <span class="ap-option-label">{{ o.label }}</span>
              <span class="ap-option-hint">{{ o.hint }}</span>
            </span>
            <el-icon v-if="displaySize === o.value" class="ap-option-check" aria-hidden="true">
              <Check />
            </el-icon>
          </button>
        </div>
      </section>

      <section class="ap-field">
        <div class="ap-field-head">
          <h3>界面密度</h3>
          <p>控制留白、控件高度与表格行距；手机端控件保持 40px 触控高度。</p>
        </div>
        <div class="ap-options ap-options-3" role="group" aria-label="界面密度">
          <button
            v-for="o in DENSITY_OPTIONS"
            :key="o.value"
            type="button"
            class="ap-option"
            :class="{ 'is-active': density === o.value }"
            :aria-pressed="density === o.value"
            @click="setDensity(o.value)"
          >
            <span class="ap-option-copy">
              <span class="ap-option-label">{{ o.label }}</span>
              <span class="ap-option-hint">{{ o.hint }}</span>
            </span>
            <el-icon v-if="density === o.value" class="ap-option-check" aria-hidden="true">
              <Check />
            </el-icon>
          </button>
        </div>
      </section>
    </el-card>

    <el-card shadow="never" class="section-card">
      <template #header>
        <div class="card-title">
          <span>效果预览</span>
          <span class="ap-preview-badge">实时生效</span>
        </div>
      </template>
      <div class="ap-preview card-subtle">
        <div class="ap-preview-row" aria-hidden="true">
          <span class="ap-preview-primary">主操作</span>
          <span class="ap-preview-secondary">次操作</span>
          <span class="ap-preview-tag">运行正常</span>
          <span class="ap-preview-link">链接文字</span>
        </div>
        <p class="ap-preview-text">
          正文示例：请求数 <b>1,284</b>，成功率 <b>98.6%</b>。修改后立即应用到当前界面。
        </p>
      </div>
    </el-card>

    <div class="ap-footer">
      <el-button :icon="RefreshLeft" @click="resetAll">恢复默认外观</el-button>
      <span class="hint">恢复默认会重置主题模式、主题色、显示大小与界面密度；外观偏好仅保存在当前浏览器。</span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, type Component } from 'vue'
import { ElMessage } from 'element-plus'
import {
  Check,
  Monitor,
  Moon,
  RefreshLeft,
  Sunny,
} from '@element-plus/icons-vue'
import { useTheme, type ThemeMode } from '@/composables/useTheme'
import { ACCENT_OPTIONS, useAccentColor } from '@/composables/useAccentColor'
import { DISPLAY_SIZE_OPTIONS, useDisplaySize } from '@/composables/useDisplaySize'
import { DENSITY_OPTIONS, useDensity } from '@/composables/useDensity'

interface ThemeOption {
  value: ThemeMode
  label: string
  hint: string
  icon: Component
}

const THEME_OPTIONS: readonly ThemeOption[] = [
  { value: 'light', label: '浅色', hint: '始终浅色', icon: Sunny },
  { value: 'dark', label: '深色', hint: '始终深色', icon: Moon },
  { value: 'system', label: '跟随系统', hint: '随系统切换', icon: Monitor },
]

const { mode, setMode } = useTheme()
const { accent, currentLabel: accentLabel, setAccentColor } = useAccentColor()
const { displaySize, currentLabel: displaySizeLabel, setDisplaySize } = useDisplaySize()
const { density, setDensity } = useDensity()

/** 读屏播报：主题色/显示大小切换后无需依赖视觉即可确认当前选择 */
const liveSummary = computed(
  () => `当前主题色：${accentLabel.value}；显示大小：${displaySizeLabel.value}`,
)

function resetAll() {
  setMode('light')
  setAccentColor('green')
  setDisplaySize('standard')
  setDensity('standard')
  ElMessage.success('已恢复默认外观（含界面密度）')
}
</script>

<style scoped>
.appearance-panel {
  min-width: 0;
}

.ap-sr-only {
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

.ap-field + .ap-field {
  margin-top: var(--nx-space-5);
  padding-top: var(--nx-space-5);
  border-top: 1px solid var(--nx-border-subtle);
}

.ap-field-head {
  min-width: 0;
}

.ap-field-head h3 {
  margin: 0;
  color: var(--nx-text);
  font-size: var(--nx-font-body);
  font-weight: 600;
  line-height: 1.4;
}

.ap-field-head p {
  margin: 2px 0 0;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.5;
  text-wrap: pretty;
}

.ap-options {
  display: grid;
  gap: var(--nx-space-2);
  margin-top: var(--nx-space-3);
}

.ap-options-3 {
  grid-template-columns: repeat(3, minmax(0, 1fr));
}

.ap-options-4 {
  grid-template-columns: repeat(4, minmax(0, 1fr));
}

.ap-option {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  min-width: 0;
  min-height: var(--nx-touch);
  padding: var(--nx-space-2) var(--nx-space-3);
  border: 1px solid var(--nx-border-subtle);
  border-radius: var(--nx-radius-md);
  background: var(--nx-surface);
  color: var(--nx-text-2);
  font-family: inherit;
  text-align: left;
  cursor: pointer;
  transition: background-color var(--nx-dur-fast) var(--nx-ease),
    border-color var(--nx-dur-fast) var(--nx-ease), color var(--nx-dur-fast) var(--nx-ease);
}

.ap-option:hover {
  border-color: var(--nx-border-strong);
  background: var(--nx-subtle);
  color: var(--nx-text);
}

.ap-option.is-active {
  border-color: var(--nx-accent);
  background: var(--nx-accent-soft);
  color: var(--nx-text);
}

.ap-option:focus-visible,
.ap-swatch-btn:focus-visible {
  outline: 2px solid var(--nx-focus-ring);
  outline-offset: 2px;
}

.ap-option-icon {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  border-radius: var(--nx-radius-md);
  background: var(--nx-inset);
  color: var(--nx-text-3);
  font-size: var(--nx-font-title);
}

.ap-option.is-active .ap-option-icon {
  background: var(--nx-surface);
  color: var(--nx-accent);
}

.ap-option-copy {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}

.ap-option-label {
  color: var(--nx-text);
  font-size: var(--nx-font-small);
  font-weight: 500;
  line-height: 1.35;
}

.ap-option-hint {
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.35;
  white-space: normal;
}

.ap-option-check {
  flex: none;
  margin-left: auto;
  color: var(--nx-accent);
  font-size: var(--nx-font-title);
}

.ap-size-glyph {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  width: 30px;
  color: inherit;
  font-weight: 600;
  line-height: 1;
}

.ap-option.is-active .ap-size-glyph {
  color: var(--nx-accent);
}

.ap-swatches {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: var(--nx-space-2);
  margin-top: var(--nx-space-3);
}

.ap-swatch-btn {
  display: flex;
  align-items: center;
  gap: var(--nx-space-2);
  min-width: 0;
  min-height: var(--nx-touch);
  padding: var(--nx-space-2) var(--nx-space-3);
  border: 1px solid var(--nx-border-subtle);
  border-radius: var(--nx-radius-md);
  background: var(--nx-surface);
  color: var(--nx-text-2);
  font-family: inherit;
  text-align: left;
  cursor: pointer;
  transition: background-color var(--nx-dur-fast) var(--nx-ease),
    border-color var(--nx-dur-fast) var(--nx-ease);
}

.ap-swatch-btn:hover {
  border-color: var(--nx-border-strong);
  background: var(--nx-subtle);
}

.ap-swatch-btn.is-active {
  border-color: var(--nx-accent);
  background: var(--nx-accent-soft);
}

.ap-swatch {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  border-radius: 50%;
  color: var(--nx-on-accent);
  font-size: var(--nx-font-small);
  box-shadow: inset 0 0 0 1px var(--nx-border-control);
}

.ap-swatch.is-green {
  background: var(--nx-accent-swatch-green);
}
.ap-swatch.is-blue {
  background: var(--nx-accent-swatch-blue);
}
.ap-swatch.is-violet {
  background: var(--nx-accent-swatch-violet);
}
.ap-swatch.is-amber {
  background: var(--nx-accent-swatch-amber);
}
.ap-swatch.is-rose {
  background: var(--nx-accent-swatch-rose);
}
.ap-swatch.is-teal {
  background: var(--nx-accent-swatch-teal);
}

.ap-swatch-btn.is-active .ap-swatch {
  box-shadow: 0 0 0 2px var(--nx-surface), 0 0 0 4px var(--nx-accent);
}

.ap-swatch-copy {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}

.ap-swatch-label {
  color: var(--nx-text);
  font-size: var(--nx-font-small);
  font-weight: 500;
  line-height: 1.35;
}

.ap-swatch-hint {
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  line-height: 1.35;
}

.ap-preview-badge {
  margin-left: auto;
  color: var(--nx-text-3);
  font-size: var(--nx-font-caption);
  font-weight: 400;
}

.ap-preview-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--nx-space-2);
}

.ap-preview-primary,
.ap-preview-secondary {
  display: inline-flex;
  align-items: center;
  height: var(--el-component-size, 32px);
  padding: 0 var(--nx-space-4);
  border-radius: var(--nx-radius-round);
  font-size: var(--nx-font-small);
  font-weight: 500;
}

.ap-preview-primary {
  border: 1px solid var(--nx-accent-solid);
  background: var(--nx-accent-solid);
  color: var(--nx-on-accent);
}

.ap-preview-secondary {
  border: 1px solid var(--nx-border-control);
  background: var(--nx-surface);
  color: var(--nx-text-2);
}

.ap-preview-tag {
  display: inline-flex;
  align-items: center;
  min-height: 24px;
  padding: 0 var(--nx-space-2);
  border: 1px solid var(--nx-success-border);
  border-radius: var(--nx-radius-sm);
  background: var(--nx-success-soft);
  color: var(--nx-success);
  font-size: var(--nx-font-caption);
  font-weight: 500;
}

.ap-preview-link {
  color: var(--nx-accent);
  font-size: var(--nx-font-small);
  font-weight: 500;
}

.ap-preview-text {
  margin: var(--nx-space-3) 0 0;
  color: var(--nx-text-2);
  font-size: var(--nx-font-body);
  line-height: 1.6;
}

.ap-preview-text b {
  color: var(--nx-text);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.ap-footer {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--nx-space-3);
}

.ap-footer .hint {
  flex: 1;
  min-width: 200px;
  font-size: var(--nx-font-caption);
}

@media (max-width: 839px) {
  .ap-options-3,
  .ap-options-4 {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

@media (max-width: 599px) {
  .ap-swatches {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}

@media (max-width: 380px) {
  .ap-options-3,
  .ap-options-4,
  .ap-swatches {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
