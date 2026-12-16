<template>
  <!-- 路由切换进度条：放在布局外，首次加载/登录页导航也能显示；导航结束/失败即隐藏 -->
  <div class="nav-progress" :class="{ 'is-on': navPending }" aria-hidden="true">
    <span class="nav-progress-bar" />
  </div>
  <router-view />
</template>

<script setup lang="ts">
// 根组件：承载全局导航进度条与路由出口（布局/登录页各自全屏）
import { navPending } from '@/router'
</script>

<style scoped>
.nav-progress {
  position: fixed;
  top: 0;
  right: 0;
  left: 0;
  z-index: 3100;
  height: 2px;
  opacity: 0;
  pointer-events: none;
  transition: opacity var(--nx-dur-fast) var(--nx-ease);
}
.nav-progress.is-on {
  opacity: 1;
}
.nav-progress-bar {
  display: block;
  height: 100%;
  width: 40%;
  border-radius: 0 2px 2px 0;
  background: var(--nx-accent);
  transform: translateX(-100%);
}
.nav-progress.is-on .nav-progress-bar {
  animation: nx-nav-progress 1.1s var(--nx-ease) infinite;
}
@keyframes nx-nav-progress {
  0% {
    transform: translateX(-100%);
  }
  100% {
    transform: translateX(350%);
  }
}
/* 精简动效：不做扫动，直接铺满一条静态细线作为「仍在加载」提示 */
@media (prefers-reduced-motion: reduce) {
  .nav-progress.is-on .nav-progress-bar {
    width: 100%;
    transform: none;
    animation: none;
    opacity: 0.85;
  }
}
</style>
