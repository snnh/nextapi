# NextAPI Web 前端

管理后台，Vue 3 + TypeScript + Vite + Element Plus + ECharts（Pinia / Vue Router / axios / dayjs / js-yaml）。

## 开发

```bash
npm install
npm run dev        # http://localhost:5173，/api 代理到 http://127.0.0.1:3220
```

后端需先运行（PostgreSQL + `cargo run`）。代理目标可用 `VITE_PROXY_TARGET` 覆盖。

## 构建

```bash
npm run build      # 产物 web/dist（先跑 npm run check 路径自检）
npm run check      # scripts/check-api-paths.mjs：校验 API 路径前缀
npm run typecheck  # vue-tsc
```

`web/dist` 由后端 rust-embed 内嵌进单二进制（Docker 多阶段构建），管理后台与 API 同源部署。
注意：后端的 `cargo build` / `cargo test` 编译期会读 `web/dist`，目录缺失会编译失败。

## 品牌与主题

- 标识由小型几何 `N`、API 尖括号和浅色线路底纹组成；`N` 对应 NextAPI，斜笔表达前进与轻量。
- `src/components/common/AppLogo.vue` 是页面内联组件，已用于登录页和侧栏；默认浅色主题为深灰 + 品牌绿，深色主题自动切换为分层灰度。
- `public/logo.svg` 为彩色横版，`public/logo-mono.svg` 为黑白灰横版，`public/favicon.svg` 为独立图标；SVG 均不依赖外部图片或字体文件。

## 代码结构

```
src/
├── api/          # http.ts（axios 实例 / 401 拦截）、types.ts（后端接口类型，唯一事实源）、
│                 # index.ts（分组 API 函数，路径自带 /api/ 前缀；页面不直接用 axios）
├── stores/       # auth.ts（会话 JWT 在后端 HttpOnly Cookie，前端不可读；localStorage 仅存用户名）
├── router/       # 路由表 + 登录守卫（Cookie 会话探测）
├── layouts/      # MainLayout.vue（侧栏导航 + 顶栏；手机端为底部主导航）
├── views/        # 路由页面：Login/Usage/Models/Keys/Settings；usage/、models/ 为分区组件
├── components/   # EChart.vue 图表封装、common/ 通用组件、stats/ 统计卡，
│                 # 其余按业务分组：models/pricing/settings/upstreams
├── composables/  # 主题/密度/断点/持久化列等复用逻辑
├── styles/       # 全局样式与主题变量
└── utils/        # format.ts（时间/金额/百分比）、consts.ts（协议/单位常量）、
                  # base.ts（部署前缀）、download.ts、clipboard.ts、chartTheme.ts
```

`scripts/check-api-paths.mjs`（`npm run check`，已串在 `build` 前）校验 `apiBase()` 不拼接 `api`、
且 `api/index.ts` 中每条请求路径都以 `/api/` 开头。
