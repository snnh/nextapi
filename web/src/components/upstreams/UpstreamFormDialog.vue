<template>
  <el-drawer
    v-model="visible"
    :title="isEdit ? '编辑上游' : '新建上游'"
    :size="isMobile ? '100%' : 'min(860px, 92vw)'"
    class="drawer-form"
    :close-on-click-modal="false"
    :before-close="onBeforeClose"
    destroy-on-close
    @closed="onClosed"
  >
    <el-form
      ref="formRef"
      :model="form"
      :rules="rules"
      :label-position="labelPosition"
      :label-width="labelPosition === 'right' ? '120px' : undefined"
      scroll-to-error
      @submit.prevent
    >
      <el-alert
        v-if="lastTest"
        class="test-alert"
        :type="lastTest.ok ? 'success' : 'error'"
        :closable="false"
        show-icon
      >
        <template #title>
          <template v-if="lastTest.ok">
            已保存 · 连通正常 HTTP {{ lastTest.status ?? '-' }} · {{ lastTest.latency_ms }}ms
          </template>
          <template v-else>
            已保存 · 连通测试失败{{ lastTest.error ? `：${lastTest.error}` : '' }}
          </template>
        </template>
      </el-alert>

      <nav class="nx-form-nav" aria-label="表单分区">
        <el-button link size="small" @click="scrollToSection('up-basic')">基础</el-button>
        <el-button
          v-if="!isCodex && !isDevin"
          link
          size="small"
          @click="scrollToSection('up-balance')"
        >
          余额/额度
        </el-button>
        <el-button v-if="isEdit" link size="small" @click="scrollToSection('up-routes')">
          模型与路由
        </el-button>
        <el-button link size="small" @click="scrollToSection('up-runtime')">运行</el-button>
        <el-button link size="small" @click="scrollToSection('up-proxy')">代理</el-button>
        <el-button link size="small" @click="scrollToSection('up-advanced')">高级</el-button>
      </nav>

      <el-divider content-position="left" id="up-basic" class="form-anchor">基础</el-divider>

      <el-form-item label="名称" prop="name">
        <el-input v-model="form.name" placeholder="上游名称（唯一）" clearable />
      </el-form-item>

      <el-form-item label="类型" prop="kind">
        <el-select
          class="w-full"
          v-model="form.kind"
          filterable
          allow-create
          default-first-option
          placeholder="选择或输入类型"
        >
          <el-option v-for="k in UPSTREAM_KINDS" :key="k" :value="k" :label="k">
            <div class="kind-option">
              <span>{{ k }}</span>
              <span v-if="KIND_HINTS[k]" class="kind-hint">{{ KIND_HINTS[k] }}</span>
            </div>
          </el-option>
        </el-select>
        <div class="hint w-full">用于识别上游类型；不确定时保持默认或选择最接近的兼容接口。</div>
      </el-form-item>

      <el-form-item label="Base URL" prop="base_url">
        <el-input v-model="form.base_url" placeholder="如 https://api.openai.com/v1" clearable />
      </el-form-item>

      <!-- 百炼共享域名 → 统一域名 / 业务空间专属域名（迁移助手；阿里云公告 2026-09-30 起共享域名不再迭代新特性） -->
      <el-form-item v-if="(workspaceDomain || unifiedDomain) && isSharedDashscope" label="百炼域名">
        <div class="ws-block">
          <div class="hint">
            当前为共享域名：阿里云百炼 dashscope.aliyuncs.com 自 2026-09-30 起不再迭代新特性，建议改用统一域名或业务空间专属域名。
          </div>
          <div v-if="unifiedDomain" class="ws-row">
            <el-button @click="applyUnifiedDomain">
              改用 {{ unifiedDomain.label }}（无需 Workspace ID）
            </el-button>
          </div>
          <div v-if="workspaceDomain" class="hint">或使用业务空间专属域名（{WorkspaceId}.{region}.maas.aliyuncs.com）：</div>
          <div v-if="workspaceDomain" class="ws-row">
            <el-input
              v-model="wsId"
              placeholder="Workspace ID（如 llm-xxxxxx）"
              autocomplete="off"
              clearable
              class="ws-id"
            />
            <el-select v-model="wsRegion" placeholder="选择地域" class="ws-region">
              <el-option
                v-for="r in workspaceDomain?.regions ?? []"
                :key="r.id"
                :label="`${r.name}（${r.id}）`"
                :value="r.id"
              />
            </el-select>
            <el-button :disabled="!wsId.trim() || !wsRegion" @click="applyWorkspaceDomain">
              填入专属域名
            </el-button>
          </div>
          <div class="hint">
            将写入 Base URL / 媒体地址 / Anthropic 分协议地址；如需通过 Anthropic 协议调用，请在「协议」中一并勾选。
          </div>
        </div>
      </el-form-item>

      <el-form-item label="协议" prop="protocols">
        <el-select
          class="w-full"
          v-model="form.protocols"
          multiple
          collapse-tags
          collapse-tags-tooltip
          placeholder="选择支持的协议"
        >
          <el-option-group label="标准协议">
            <el-option v-for="p in STANDARD_PROTOCOLS" :key="p" :label="PROTOCOL_LABELS[p]" :value="p" />
          </el-option-group>
          <el-option-group label="图片协议（媒体请求）">
            <el-option v-for="p in IMAGE_PROTOCOLS" :key="p" :label="PROTOCOL_LABELS[p]" :value="p" />
          </el-option-group>
        </el-select>
        <div class="hint w-full">可多选；请按上游实际支持的协议勾选，网关会据此选择透传或转换。</div>
      </el-form-item>

      <el-form-item v-if="standardSelected.length" label="优先级">
        <ProtocolPriorityEditor v-model="form.protocolPriority" :selected="standardSelected" />
      </el-form-item>

      <el-form-item v-if="pbuProtocols.length" label="分协议地址">
        <div class="pbu-block">
          <div v-for="proto in pbuProtocols" :key="proto" class="pbu-row">
            <span class="pbu-label">{{ PROTOCOL_LABELS[proto] ?? proto }}</span>
            <el-input
              v-model="form.protocolBaseUrls[proto]"
              :placeholder="`（可选）${PROTOCOL_LABELS[proto] ?? proto} 请求的独立根地址；留空 = 用 Base URL`"
              clearable
            />
          </div>
          <div class="hint">留空时使用 Base URL。各协议可共用同一 API Key，也可以分别配置地址。</div>
        </div>
      </el-form-item>

      <!-- Codex 渠道：OAuth 凭证（auth.json 粘贴） -->
      <template v-if="isCodex">
        <el-form-item label="OAuth 凭证">
          <div class="api-key-block">
            <div v-if="isEdit && form.hasOauth" class="oauth-state">
              <el-tag effect="plain" type="success" size="small">已授权</el-tag>
              <span class="hint">账号 {{ form.oauthAccountId || '-' }}</span>
              <span class="hint">令牌有效期至 {{ form.oauthExpiresAt ? fmtTime(form.oauthExpiresAt) : '-' }}</span>
              <el-button size="small" :loading="oauthRefreshing" @click="refreshOAuth">手动刷新</el-button>
            </div>
            <el-input
              v-model="form.auth_json"
              type="textarea"
              :rows="5"
              class="mono"
              autocomplete="off"
              data-lpignore="true"
              data-1p-ignore
              :placeholder="
                isEdit && form.hasOauth
                  ? '留空保持现有凭证；粘贴新的 auth.json 覆盖'
                  : '粘贴 codex CLI 的 ~/.codex/auth.json 全文（含 tokens.access_token / refresh_token）'
              "
            />
            <el-alert
              v-if="authJsonInvalid"
              type="warning"
              :closable="false"
              show-icon
              class="auth-json-warn"
              title="auth.json 格式异常：无法解析为 JSON 或缺少 tokens 字段，请确认粘贴的是完整文件"
            />
            <div class="hint mt-2">
              获取方式：本机安装 codex CLI 执行 <span class="mono">codex login</span>
              后复制 ~/.codex/auth.json。凭证会加密保存，到期自动刷新；内置授权流程（免 CLI）将在后续版本提供。
            </div>
          </div>
        </el-form-item>

        <!-- Codex 传输方式：auto=WS 优先（官方 CLI 行为），失败自动回落 HTTP -->
        <el-form-item label="传输方式">
          <el-select class="w-260" v-model="form.codexTransport">
            <el-option label="auto（WebSocket 优先，失败回落 HTTP）" value="auto" />
            <el-option label="WebSocket（仅 WS）" value="ws" />
            <el-option label="HTTP SSE" value="http" />
          </el-select>
          <div class="hint">
            官方 CLI 首选 Responses WebSocket（<span class="mono">wss://…/responses</span>，单帧
            <span class="mono">response.create</span>）；v1 不走代理，走代理的上游请选 HTTP。
          </div>
        </el-form-item>

        <!-- 官方客户端指纹模拟：预设开启，避免上游按非官方流量区别对待 -->
        <el-form-item label="指纹模拟">
          <el-switch v-model="form.codexFingerprint" />
          <span class="hint ml-2">
            模拟官方客户端请求头（User-Agent / originator / session-id / x-client-request-id /
            x-codex-window-id / x-codex-turn-metadata）与请求体字段（client_metadata / include /
            prompt_cache_key / reasoning / parallel_tool_calls / tool_choice）；已有值一律保留。
          </span>
        </el-form-item>
        <el-form-item v-if="form.codexFingerprint" label="User-Agent">
          <el-input
            v-model="form.codexUserAgent"
            :placeholder="CODEX_DEFAULT_USER_AGENT"
            autocomplete="off"
            data-lpignore="true"
            data-1p-ignore
          />
          <div class="hint">留空使用内置预设；上游按 UA 区分客户端时可在此覆盖。</div>
        </el-form-item>
      </template>
      <el-form-item v-else label="API Key" prop="api_key">
        <div v-if="isEdit" class="api-key-block">
          <div class="api-key-row">
            <el-tag effect="plain" v-if="form.hasApiKey" type="success" size="small" class="api-key-tag">已设置</el-tag>
            <el-tag effect="plain" v-else type="info" size="small" class="api-key-tag">未设置</el-tag>
            <el-input
              v-model="form.api_key"
              type="password"
              show-password
              autocomplete="new-password"
              data-lpignore="true"
              data-1p-ignore
              class="api-key-input"
              :placeholder="form.hasApiKey ? '留空保持不变' : '输入新的 Key'"
              clearable
            />
            <el-button
              v-if="form.hasApiKey && !form.clearKey"
              link
              type="danger"
              size="small"
              @click="form.clearKey = true"
            >
              清除 Key
            </el-button>
            <el-button
              v-else-if="form.clearKey"
              link
              size="small"
              @click="form.clearKey = false"
            >
              撤销清除
            </el-button>
          </div>
        </div>
        <el-input
          v-else
          v-model="form.api_key"
          type="password"
          show-password
          autocomplete="new-password"
          data-lpignore="true"
          data-1p-ignore
          placeholder="（可选）无 Key 也可保存，网关调用会失败"
          clearable
        />
      </el-form-item>

      <!-- Devin 渠道：CLI PKCE 无头授权 → session token -->
      <el-form-item v-if="isDevin" label="Devin 授权">
        <div class="api-key-block">
          <div class="hint">
            凭证为 devin CLI 的 session token（<span class="mono">devin-session-token$…</span>）：
            点击「开始授权」在浏览器登录 Devin 账号完成授权，把页面给出的授权码粘贴回来兑换，
            token 自动填入上方 API Key（保存后加密存储）。token 过期后重新授权即可（本期不自动刷新）。
          </div>
          <div class="oauth-state">
            <el-button size="small" :loading="devinAuthLoading" @click="devinStartAuth">
              开始授权
            </el-button>
            <el-input
              v-model="devinCode"
              size="small"
              class="devin-code"
              placeholder="粘贴授权码（code）"
              clearable
            />
            <el-button
              size="small"
              type="primary"
              :loading="devinExchangeLoading"
              :disabled="!devinCode.trim()"
              @click="devinExchange"
            >
              兑换并填入
            </el-button>
          </div>
          <div class="hint">
            也可手动粘贴本机 devin CLI 的
            <span class="mono">~/.local/share/devin/credentials.toml</span> 中的
            <span class="mono">windsurf_api_key</span> 到上方 API Key。
          </div>
        </div>
      </el-form-item>

      <!-- Devin 渠道：CLI 环境模拟（头提示词 / sentry-trace / <system_info>） -->
      <el-form-item v-if="isDevin" label="CLI 环境模拟">
        <el-switch v-model="form.cliEmulation" />
        <span class="hint ml-2">
          按官方 devin CLI 形态出站：f2 用 CLI 头提示词（17682B，末行按模型渲染）并把调用方的
          system 提示词追加在后，出站头补 <span class="mono">sentry-trace</span>（不发 UA），
          并按下方模板注入 <span class="mono">&lt;system_info&gt;</span>。关闭则用极简身份提示词。
        </span>
      </el-form-item>
      <template v-if="isDevin && form.cliEmulation">
        <el-form-item label="注入 system_info">
          <el-switch v-model="form.systemInfoEnabled" />
          <span class="hint ml-2">
            以 source=1 注入会话首条环境信息（官方 CLI 行为）；关闭即不注入。
          </span>
        </el-form-item>
        <el-form-item v-if="form.systemInfoEnabled" label="system_info 模板">
          <el-input
            v-model="form.systemInfoTemplate"
            type="textarea"
            :rows="7"
            spellcheck="false"
            placeholder="留空=不注入"
          />
          <div class="hint">
            可用变量：<span class="mono">{{ systemInfoVarHint }}</span>；
            未识别的占位符原样保留。调用方可用请求头
            <span class="mono">X-System-Info-&lt;变量名&gt;</span> 或请求体
            <span class="mono">metadata</span> 覆盖同名变量（请求头优先）。
          </div>
        </el-form-item>
      </template>

      <div v-if="!isEdit" class="hint form-note">
        保存后可继续拉取上游模型并创建路由，或开启自动同步。
      </div>

      <!-- 余额/额度查询：codex/devin 已有专用额度，不显示 -->
      <template v-if="!isCodex && !isDevin">
        <el-divider content-position="left" id="up-balance" class="form-anchor">
          余额/额度
          <el-button link type="primary" size="small" class="anchor-toggle" @click="balanceOpen = !balanceOpen">
            {{ balanceOpen ? '收起' : '展开' }}
          </el-button>
        </el-divider>
        <div v-show="balanceOpen">
        <el-alert
          v-if="balanceError"
          class="balance-error"
          type="error"
          :closable="false"
          show-icon
          role="alert"
          :title="balanceError"
        />
        <el-form-item label="查询方式">
          <el-select class="w-full" v-model="form.balanceAdapter">
            <el-option label="自动（按上游类型识别）" value="auto" />
            <el-option label="关闭" value="off" />
            <el-option label="DeepSeek 余额" value="deepseek" />
            <el-option label="Kimi 余额" value="kimi" />
            <el-option label="OpenRouter 余额（Management Key）" value="openrouter" />
            <el-option label="Zenmux 余额（Management Key）" value="zenmux" />
            <el-option label="智谱 GLM 套餐额度（实验性）" value="zhipu" />
            <el-option label="MiniMax Token Plan 额度" value="minimax" />
            <el-option label="OpenAI billing 兼容" value="openai_billing" />
            <el-option label="阿里云账户余额（AK/SK）" value="aliyun" />
            <el-option label="阿里云 Token Plan 额度（AK/SK）" value="aliyun_tokenplan" />
            <el-option label="百度智能云账户余额（AK/SK）" value="baidu" />
            <el-option label="腾讯云账户余额（SecretId/SecretKey）" value="tencent" />
            <el-option label="腾讯云 Token Plan 额度（SecretId/SecretKey）" value="tencent_tokenplan" />
            <el-option label="火山引擎账户余额（AK/SK）" value="volcengine" />
            <el-option label="自定义端点" value="custom" />
          </el-select>
          <div class="hint">
            自动识别 DeepSeek / Kimi / OpenRouter / Zenmux / 智谱，以及内置预设的阿里云、百度、腾讯云、火山方舟（Token Plan 按域名自动区分）；MiniMax Token Plan 由预设自动选择，OpenAI billing 与自定义需手动选择。云厂商余额需要单独填写 AK/SK，不回退推理 API Key。
          </div>
        </el-form-item>

        <template v-if="form.balanceAdapter === 'custom'">
          <el-form-item label="端点 URL">
            <el-input
              v-model="form.balanceUrl"
              class="balance-url-input"
              placeholder="/api/user/self 或 https://public.example.com/api/balance"
              clearable
            />
            <div class="hint">
              以 / 开头拼到上游 origin；否则拼到 base_url；绝对地址仅允许公网 HTTPS。
            </div>
          </el-form-item>
          <el-form-item label="鉴权 Header">
            <div class="balance-grid">
              <el-input v-model="form.balanceHeader" placeholder="Header 名，留空=匿名" clearable />
              <el-input v-model="form.balancePrefix" placeholder="值前缀，如 Bearer " clearable />
            </div>
          </el-form-item>
          <el-form-item label="字段路径">
            <div class="balance-grid balance-grid-3">
              <el-input v-model="form.balanceAmountPath" class="balance-amount-input" placeholder="余额路径，如 data.balance" clearable />
              <el-input v-model="form.balanceCurrencyPath" class="balance-currency-input" placeholder="币种路径，如 data.currency" clearable />
              <el-input v-model="form.balanceCurrency" class="balance-currency-input" placeholder="或固定币种，如 CNY" clearable />
            </div>
            <div class="hint">余额路径必填；币种路径与固定币种二选一。支持对象点路径与数组下标。</div>
          </el-form-item>
          <el-form-item label="可选映射">
            <div class="balance-grid balance-grid-3">
              <el-input v-model="form.balanceTotalPath" placeholder="总额路径（可选）" clearable />
              <el-input v-model="form.balanceUsedPath" placeholder="已用路径（可选）" clearable />
              <el-input v-model="form.balanceResetPath" placeholder="重置时间路径（可选）" clearable />
            </div>
          </el-form-item>
        </template>

        <template v-if="isCloudBalance">
          <el-form-item label="AccessKey ID / SecretId">
            <el-input
              v-model="form.balanceAccessKeyId"
              class="balance-ak-input"
              placeholder="云厂商 AccessKey ID / SecretId（非敏感）"
              clearable
            />
            <div class="hint">
              阿里云 RAM / 百度 AccessKey / 腾讯云 SecretId / 火山引擎 Access Key ID；建议使用只读权限子账号。
            </div>
          </el-form-item>
          <el-form-item v-if="needsTencentRegion" label="云地域">
            <el-select v-model="form.balanceRegion" class="w-full">
              <el-option label="华南地区（广州）ap-guangzhou" value="ap-guangzhou" />
              <el-option label="亚太东南（新加坡）ap-singapore" value="ap-singapore" />
            </el-select>
            <div class="hint">腾讯云 Token Plan 个人版接口地域，默认广州。</div>
          </el-form-item>
        </template>

        <el-form-item :label="isCloudBalance ? 'AccessKey Secret / SecretKey' : '查询凭证'">
          <div v-if="isEdit" class="api-key-block">
            <div class="api-key-row">
              <el-tag effect="plain" v-if="form.hasBalanceKey" type="success" size="small" class="api-key-tag">已设置</el-tag>
              <el-tag effect="plain" v-else type="info" size="small" class="api-key-tag">未设置</el-tag>
              <el-input
                v-model="form.balance_key"
                type="password"
                show-password
                autocomplete="new-password"
                data-lpignore="true"
                data-1p-ignore
                class="api-key-input balance-secret-input"
                :disabled="form.clearBalanceKey"
                :placeholder="
                  form.hasBalanceKey
                    ? '留空保持不变'
                    : isCloudBalance
                      ? '输入 AccessKey Secret / SecretKey'
                      : '输入独立查询 Key（留空回退推理 Key）'
                "
                clearable
              />
              <el-button
                v-if="form.hasBalanceKey && !form.clearBalanceKey"
                link
                type="danger"
                size="small"
                @click="form.clearBalanceKey = true"
              >
                清除凭证
              </el-button>
              <el-button
                v-else-if="form.clearBalanceKey"
                link
                size="small"
                @click="form.clearBalanceKey = false"
              >
                撤销清除
              </el-button>
            </div>
            <div class="hint">
              <template v-if="isCloudBalance">
                云厂商余额查询使用 AK/SK 签名，凭证不回退推理 API Key；编辑时留空保持原 Secret。
              </template>
              <template v-else>
                OpenRouter / Zenmux 需单独 Management Key，普通推理 Key 会 403；留空则回退推理 Key。
              </template>
            </div>
          </div>
          <el-input
            v-else
            v-model="form.balance_key"
            type="password"
            show-password
            autocomplete="new-password"
            data-lpignore="true"
            data-1p-ignore
            class="balance-secret-input"
            :placeholder="isCloudBalance ? 'AccessKey Secret / SecretKey' : '（可选）独立查询 Key；留空回退推理 Key'"
            clearable
          />
        </el-form-item>
        </div>
      </template>

      <template v-if="isEdit">
        <el-divider content-position="left" id="up-routes" class="form-anchor">模型与路由</el-divider>

        <el-form-item label="同步策略">
          <div class="w-full">
            <el-radio-group v-model="form.model_sync">
              <el-radio-button value="manual">手动管理</el-radio-button>
              <el-radio-button value="auto">跟随上游自动更新</el-radio-button>
            </el-radio-group>
            <div class="hint mt-2">
              自动模式会按系统设置的间隔拉取上游模型并同步路由：新模型自动创建，消失的模型自动移除；
              手动创建的路由不受影响。保存后生效。
            </div>
          </div>
        </el-form-item>

        <el-form-item v-if="form.model_sync === 'auto'" label="排除名单">
          <el-select
            class="w-full"
            v-model="form.model_exclude"
            multiple
            filterable
            allow-create
            default-first-option
            placeholder="输入模型名回车加入：同步时跳过，已托管的会移除"
          >
            <el-option v-for="m in form.model_exclude" :key="m" :value="m" :label="m" />
          </el-select>
        </el-form-item>

        <el-form-item label="模型列表">
          <div class="models-block">
            <!-- 已添加到本上游的模型：可直接移除（自动托管模型会同时加入排除名单） -->
            <div v-if="configuredModels.length || routesError || configuredError" class="configured-block">
              <div class="configured-head">
                <span class="configured-title">已配置的模型</span>
                <span class="hint">{{ configuredModels.length }} 个</span>
                <span class="spacer" />
                <el-button link size="small" :loading="routesLoading" @click="loadUpstreamRoutes()">
                  刷新
                </el-button>
              </div>
              <div v-if="routesError" class="configured-error">
                <span class="hint">已配置模型加载失败：{{ routesError }}</span>
              </div>
              <div v-else-if="configuredError" class="configured-error">
                <span class="hint">操作失败：{{ configuredError }}</span>
              </div>
              <div v-else class="configured-list">
                <div v-for="g in configuredModels" :key="g.model" class="configured-row">
                  <div class="configured-main">
                    <span class="mono model-name">{{ g.model }}</span>
                    <el-tag v-if="g.autoCount" size="small" type="primary" effect="plain">自动</el-tag>
                    <el-tag v-if="g.manualCount" size="small" type="success" effect="plain">手动</el-tag>
                    <span v-if="g.otherPatterns.length" class="hint configured-alias">
                      对外名：{{ g.otherPatterns.join('、') }}
                    </span>
                  </div>
                  <el-button
                    link
                    type="danger"
                    size="small"
                    class="model-action"
                    :loading="removingModel === g.model"
                    :disabled="!!removingModel && removingModel !== g.model"
                    @click="removeConfiguredModel(g)"
                  >
                    移除
                  </el-button>
                </div>
              </div>
              <div class="hint configured-hint">
                手动路由会立即移除；自动托管模型会同时加入排除名单并删除路由，避免下次同步重新创建。
              </div>
            </div>
            <div class="models-toolbar">
              <el-button size="small" :loading="modelsLoading" @click="fetchModels">拉取模型列表</el-button>
              <el-input
                v-if="modelItems.length"
                v-model="modelSearch"
                size="small"
                placeholder="搜索模型名"
                aria-label="搜索模型名"
                clearable
                class="model-search"
                :prefix-icon="Search"
                @keyup.enter.stop
              />
              <el-select
                v-if="modelItems.length && !usingCache"
                v-model="modelStatusFilter"
                size="small"
                class="model-filter"
                aria-label="按路由状态筛选模型"
              >
                <el-option label="全部状态" value="all" />
                <el-option label="仅未路由" value="new" />
                <el-option label="已路由（本上游）" value="routed" />
                <el-option label="占用 / 排除" value="other" />
              </el-select>
              <span v-if="modelItems.length" class="hint">{{ modelStatsText }}</span>
            </div>
            <div class="models-meta">
              <span v-if="modelsFetchedAt && !usingCache" class="hint">最近拉取：{{ fmtTime(modelsFetchedAt) }}</span>
              <span v-if="usingCache" class="hint">以下为缓存列表，点击「拉取模型列表」获取最新状态</span>
            </div>
            <el-alert v-if="modelsError" type="error" :closable="false" :title="modelsError" class="mb-2" />
            <el-checkbox-group v-if="filteredItems.length && !usingCache" v-model="selectedModels">
              <div v-for="it in filteredItems" :key="it.name" class="model-row">
                <el-tooltip :disabled="!rowDisabled(it)" :content="rowDisabledReason(it)" placement="top">
                  <el-checkbox :value="it.name" :disabled="rowDisabled(it)" class="model-check">
                    <span class="model-name">{{ it.name }}</span>
                  </el-checkbox>
                </el-tooltip>
                <el-button
                  class="model-copy"
                  link
                  size="small"
                  :icon="CopyDocument"
                  aria-label="复制模型名"
                  title="复制模型名"
                  @click.stop="copyText(it.name, '已复制模型名')"
                />
                <el-button
                  v-if="it.status === 'excluded'"
                  link
                  type="primary"
                  size="small"
                  class="model-action"
                  :loading="restoringModel === it.name"
                  @click="restoreExcludedModel(it.name)"
                >
                  恢复
                </el-button>
                <el-tag size="small" :type="MODEL_TAG[it.status]" effect="plain">{{ MODEL_STATUS[it.status] }}</el-tag>
              </div>
            </el-checkbox-group>
            <div v-else-if="filteredItems.length && usingCache" class="cache-list tag-group">
              <el-tag v-for="m in filteredItems" :key="m.name" size="small" effect="plain">
                {{ m.name }}
              </el-tag>
            </div>
            <div v-else-if="modelItems.length" class="hint">无匹配「{{ modelSearch }}」的模型。</div>
            <div v-else class="hint">
              尚未拉取；点击「拉取模型列表」查看该上游可用模型，或在下方手动输入模型 ID。
            </div>
            <div v-if="modelItems.length && !usingCache" class="models-actions">
              <template v-if="form.model_sync === 'auto'">
                <el-button size="small" type="primary" :loading="syncing" @click="syncNow">立即同步（全量对账）</el-button>
              </template>
              <template v-else>
                <el-button size="small" :disabled="!newModelNames.length" @click="selectedModels = [...newModelNames]">
                  全选新模型（{{ newModelNames.length }}）
                </el-button>
                <el-button
                  size="small"
                  type="primary"
                  :disabled="!selectedModels.length"
                  :loading="syncing"
                  @click="addSelected"
                >
                  添加选中模型（{{ selectedModels.length }}）
                </el-button>
              </template>
            </div>
            <div v-if="modelItems.length && !usingCache" class="hint models-instant-hint">
              「添加模型 / 立即同步」会立即写入，不受底部「保存」影响；「保存」只提交上方表单配置。
            </div>
            <el-alert
              v-if="syncReport"
              type="success"
              :closable="false"
              class="mt-2"
              :title="syncReportText"
            />
            <!-- 手动输入模型 ID：无 /models 能力或拉取失败的渠道的兜底入口 -->
            <div class="manual-add">
              <div class="manual-add-head">
                <span class="manual-add-title">手动添加模型 ID</span>
                <span class="hint">拉取失败或上游没有模型列表接口时，可直接输入；支持用逗号、空格或换行批量粘贴</span>
              </div>
              <div class="manual-add-row">
                <el-input
                  v-model="manualInput"
                  size="small"
                  placeholder="如 gpt-5.2, claude-opus-4-6（回车添加）"
                  clearable
                  @keyup.enter.stop="addManualModels"
                />
                <el-button size="small" :disabled="!manualInput.trim()" @click="addManualModels">添加</el-button>
              </div>
              <div v-if="manualPending.length" class="manual-pending">
                <el-tag effect="plain"
                  v-for="m in manualPending"
                  :key="m"
                  size="small"
                  closable
                  class="manual-tag"
                  @close="removeManual(m)"
                >
                  {{ m }}
                </el-tag>
                <el-button size="small" type="primary" :loading="syncing" @click="submitManual">
                  添加以上模型（{{ manualPending.length }}）
                </el-button>
              </div>
            </div>
          </div>
        </el-form-item>
      </template>
      <el-divider content-position="left" id="up-runtime" class="form-anchor">运行</el-divider>

      <el-row :gutter="16">
        <el-col :xs="24" :sm="12">
          <el-form-item label="超时（ms）" prop="timeout_ms">
            <el-input-number class="w-200" v-model="form.timeout_ms" :min="0" :step="1000" />
          </el-form-item>
        </el-col>
        <el-col :xs="24" :sm="12">
          <el-form-item label="熔断阈值" prop="breaker_threshold">
            <el-input-number
              class="w-200"
              v-model="form.breaker_threshold"
              :min="0"
              :step="1"
              :disabled="!form.autoDisable"
              />
          </el-form-item>
        </el-col>
        <el-col :xs="24" :sm="12">
          <el-form-item label="自动禁用" prop="autoDisable">
            <div class="nx-switch-line">
              <el-switch v-model="form.autoDisable" />
              <span class="hint">
                {{ form.autoDisable
                  ? '允许被自动禁用；还需在系统设置里打开「上游自动禁用」（默认关闭）'
                  : '该上游永不自动禁用，失败仅记日志并故障转移' }}
              </span>
            </div>
          </el-form-item>
        </el-col>
        <el-col :xs="24" :sm="12">
          <el-form-item label="探测模型" prop="probe_model">
            <el-input v-model="form.probe_model" placeholder="（可选）连通性测试使用的模型名" clearable />
          </el-form-item>
        </el-col>
        <el-col :xs="24" :sm="12">
          <el-form-item label="启用" prop="enabled">
            <el-switch v-model="form.enabled" />
          </el-form-item>
        </el-col>
      </el-row>

      <el-divider content-position="left" id="up-proxy" class="form-anchor">代理</el-divider>

      <el-row :gutter="16">
        <el-col :xs="24" :sm="12">
          <el-form-item label="使用代理" prop="use_proxy">
            <el-switch v-model="form.use_proxy" />
          </el-form-item>
        </el-col>
        <el-col :xs="24" :sm="12">
          <el-form-item label="代理" prop="proxy_id">
            <el-select
              class="w-full"
              v-model="form.proxy_id"
              clearable
              :disabled="!form.use_proxy"
              placeholder="（跟随系统默认代理）"
            >
              <el-option label="（跟随系统默认代理）" value="" />
              <el-option v-for="p in proxies" :key="p.id" :value="p.id" :label="p.name" />
            </el-select>
          </el-form-item>
        </el-col>
      </el-row>

      <el-divider content-position="left" id="up-advanced" class="form-anchor">高级</el-divider>

      <el-collapse v-model="advancedOpen">
        <el-collapse-item name="advanced">
          <template #title>覆盖项与媒体地址</template>
          <el-form-item label="覆盖项" label-width="120px">
            <OverridesEditor v-model="form.overrides" />
          </el-form-item>
          <el-form-item label="媒体地址" label-width="120px" prop="media_base_url">
            <el-input
              v-model="form.media_base_url"
              placeholder="（可选）图片媒体请求基础地址，如阿里百炼原生 DashScope 根；留空回退 base_url"
              clearable
            />
          </el-form-item>
          <el-form-item label="能力矩阵" label-width="120px">
            <div class="caps-grid">
              <span class="caps-label">流式</span>
              <el-select class="w-170" v-model="form.capStream">
                <el-option label="未设置（假设支持）" value="unset" />
                <el-option label="明确支持" value="on" />
                <el-option label="不支持（路由过滤）" value="off" />
              </el-select>
              <span class="caps-label">工具调用</span>
              <el-select class="w-170" v-model="form.capTools">
                <el-option label="未设置（假设支持）" value="unset" />
                <el-option label="明确支持" value="on" />
                <el-option label="不支持（路由过滤）" value="off" />
              </el-select>
              <span class="caps-label">视觉（图片输入）</span>
              <el-select class="w-170" v-model="form.capVision">
                <el-option label="未设置（假设支持）" value="unset" />
                <el-option label="明确支持" value="on" />
                <el-option label="不支持（路由过滤）" value="off" />
              </el-select>
              <span class="caps-label">最大上下文</span>
              <el-input-number
                class="w-170"
                v-model="form.capMaxContext"
                :min="0"
                :step="8192"
                placeholder="tokens"
                />
            </div>
            <div class="hint mt-2">
              标记「不支持」的能力，带该需求的请求路由时自动跳过此上游；最大上下文仅记录展示，暂不参与过滤。
            </div>
          </el-form-item>
          <el-form-item label="参数整形" label-width="120px">
            <div class="caps-grid">
              <span class="caps-label">思考形状</span>
              <el-select class="w-260" v-model="form.paramThinkingStyle">
                <el-option label="不声明（按协议规范）" value="" />
                <el-option label="thinking{type}（默认标准形状）" value="thinking" />
                <el-option label="enable_thinking（百炼 Qwen 私有开关）" value="enable_thinking" />
                <el-option label="仅强度 effort（如 Kimi K3）" value="effort_only" />
                <el-option label="固定开启（如 GLM-5.3）" value="fixed" />
                <el-option label="budget_tokens（旧版扩展思考）" value="extended" />
                <el-option label="adaptive（MiniMax M4/M3.1；恒开思考）" value="adaptive" />
                <el-option label="adaptive + 保留 disabled（MiniMax M3）" value="adaptive_keep_disabled" />
                <el-option label="reasoning 对象（OpenRouter）" value="reasoning_object" />
                <el-option label="全部移除（不支持思考）" value="none" />
              </el-select>
              <span class="caps-label">强度字段</span>
              <el-input
                class="w-260"
                v-model="form.paramEffortField"
                placeholder="（可选）点路径，如 output_config.effort"
                clearable
              />
              <template v-if="form.paramThinkingStyle === 'extended'">
                <span class="caps-label">思考预算</span>
                <el-input-number
                  class="w-200"
                  v-model="form.paramThinkingBudget"
                  :min="0"
                  :step="1024"
                  placeholder="budget_tokens"
                />
              </template>
              <span class="caps-label">剔除字段</span>
              <el-select
                class="w-300"
                v-model="form.paramStrip"
                multiple
                filterable
                allow-create
                default-first-option
                placeholder="（可选）输入点路径后回车，如 generationConfig.temperature"
              />
              <span class="caps-label">max_tokens 字段</span>
              <el-select class="w-260" v-model="form.paramMaxTokensField">
                <el-option label="不声明（保持入口字段名）" value="" />
                <el-option label="max_tokens" value="max_tokens" />
                <el-option label="max_completion_tokens" value="max_completion_tokens" />
              </el-select>
              <template v-if="form.protocols.includes('gemini')">
                <span class="caps-label">回传思考内容</span>
                <el-select class="w-170" v-model="form.paramIncludeThoughts">
                  <el-option label="未设置" value="unset" />
                  <el-option label="开启（includeThoughts）" value="on" />
                  <el-option label="关闭" value="off" />
                </el-select>
              </template>
              <template v-if="form.protocols.includes('anthropic')">
                <span class="caps-label">消息级 system</span>
                <el-select class="w-260" v-model="form.paramMidConversationSystem">
                  <el-option label="未设置（保留消息级 system）" value="unset" />
                  <el-option label="强制保留" value="on" />
                  <el-option label="合并到顶层 system（兼容旧渠道）" value="off" />
                </el-select>
              </template>
            </div>
            <div class="hint mt-2">
              同一协议下各上游对思考与采样参数的接受形状不同：按上游官方文档声明后，网关会在透传和协议转换时统一改写请求体；
              全部留空表示不改写（保持客户端原样）。Anthropic 兼容渠道若不接受 messages[role=system]，
              请把「消息级 system」设为合并到顶层；使用 DeepSeek 延迟加载/工具追加（tool_addition）时
              需保留消息级 system，合并到顶层会导致工具追加块被丢弃并记降级。
            </div>
          </el-form-item>
        </el-collapse-item>
      </el-collapse>
    </el-form>

    <template #footer>
      <el-button @click="onCancel">取消</el-button>
      <el-button :loading="saving" @click="submit(false)">保存</el-button>
      <el-button type="primary" :loading="saving" @click="submit(true)">保存并测试</el-button>
    </template>
  </el-drawer>
</template>

<script setup lang="ts">
import { isSafeExternalUrl } from '@/utils/base'
import { scrollToSection as scrollToSectionBase } from '@/utils/scroll'
import { computed, nextTick, reactive, ref, watch } from 'vue'
import { fmtTime } from '@/utils/format'
import { ElMessage, ElMessageBox, type FormInstance, type FormRules } from 'element-plus'
import { CopyDocument, Search } from '@element-plus/icons-vue'
import { copyText } from '@/utils/clipboard'
import { useDirtyGuard } from '@/composables/useDirtyGuard'
import { bumpRouteRevision, useModelBadges } from '@/composables/useModelBadges'
import { useBreakpoint } from '@/composables/useBreakpoint'
import {
  DEFAULT_PRIORITY,
  PROTOCOL_LABELS,
  PROTOCOL_OPTIONS,
  STANDARD_PROTOCOLS,
  UPSTREAM_KINDS,
  DEVIN_DEFAULT_SYSTEM_INFO,
  DEVIN_SYSTEM_INFO_VARS,
} from '@/utils/consts'
import { routeApi, upstreamApi } from '@/api'
import { errMsg } from '@/api/http'
import type {
  BalanceAdapterId,
  BalanceConfig,
  ModelSyncReport,
  TestResp,
  Overrides,
  ParamStyle,
  Preset,
  ProtocolName,
  ProxyOut,
  UpstreamExtra,
  UpstreamIn,
  UpstreamModelItem,
  UpstreamOut,
  UnifiedDomain,
  WorkspaceDomain,
  RouteItem,
  RouteOut,
} from '@/api/types'
import OverridesEditor from './OverridesEditor.vue'
import ProtocolPriorityEditor from './ProtocolPriorityEditor.vue'

const props = defineProps<{ proxies: ProxyOut[]; presets?: Preset[] }>()
const emit = defineEmits<{ (e: 'saved'): void }>()

const IMAGE_PROTOCOLS = PROTOCOL_OPTIONS.filter((o) => o.value.startsWith('images_')).map((o) => o.value)

/** Codex 上游默认值（与后端 upstream/codex.rs 常量一致） */
const CODEX_DEFAULT_BASE_URL = 'https://chatgpt.com/backend-api/codex'
/** Devin 上游默认值（与后端 upstream/devin/mod.rs 常量一致） */
const DEVIN_DEFAULT_BASE_URL = 'https://server.codeium.com'
const CODEX_DEFAULT_USER_AGENT =
  'codex-tui/0.153.4 (Windows 10.0.26200; x86_64) WindowsTerminal (codex-tui; 0.153.4)'

const visible = ref(false)
const saving = ref(false)
const isEdit = ref(false)
const lastTest = ref<TestResp | null>(null)
const editingId = ref('')
const advancedOpen = ref<string[]>([])
/** 余额/额度属低频配置：新建默认收起，已有配置的编辑态默认展开 */
const balanceOpen = ref(false)
const formRef = ref<FormInstance>()

const MODEL_STATUS: Record<UpstreamModelItem['status'], string> = {
  new: '未路由',
  routed_manual: '已路由·手动',
  routed_auto: '已路由·自动',
  routed_other: '其他上游占用',
  excluded: '已排除',
}
const MODEL_TAG: Record<UpstreamModelItem['status'], 'success' | 'info' | 'warning' | 'danger' | 'primary'> = {
  new: 'info',
  routed_manual: 'success',
  routed_auto: 'primary',
  routed_other: 'warning',
  excluded: 'danger',
}

/** kind 下拉选项的补充说明（仅常见项，未列出的不显示） */
const KIND_HINTS: Record<string, string> = {
  openai_compatible: 'OpenAI 兼容接口（多数国产 / 聚合渠道）',
  google: 'Google Gemini 官方',
  minimax: 'MiniMax（含 Token Plan 订阅 Key）',
  codex: 'ChatGPT Codex OAuth 渠道（粘贴 auth.json）',
  devin: 'Devin OAuth 渠道（CLI PKCE 授权 → Responses 接口）',
  custom: '自定义类型标识',
}

interface FormState {
  name: string
  kind: string
  base_url: string
  api_key: string
  hasApiKey: boolean
  clearKey: boolean
  protocols: ProtocolName[]
  protocolPriority: ProtocolName[]
  timeout_ms: number
  breaker_threshold: number
  /** 上游自动禁用（extra.auto_disable；关闭=该渠道永不自动禁用） */
  autoDisable: boolean
  probe_model: string
  enabled: boolean
  use_proxy: boolean
  proxy_id: string
  overrides: Overrides
  media_base_url: string
  capStream: 'unset' | 'on' | 'off'
  capTools: 'unset' | 'on' | 'off'
  capVision: 'unset' | 'on' | 'off'
  capMaxContext: number | undefined
  model_sync: 'manual' | 'auto'
  model_exclude: string[]
  /** 渠道参数整形（extra.params）：思考参数形状；空串=不声明 */
  paramThinkingStyle: '' | NonNullable<ParamStyle['thinking_style']>
  /** 思考强度落点（点路径；空=按协议规范落点） */
  paramEffortField: string
  /** 需要剔除的字段点路径 */
  paramStrip: string[]
  /** Chat 协议 max_tokens 字段名；空=不声明 */
  paramMaxTokensField: '' | 'max_tokens' | 'max_completion_tokens'
  /** thinking_style=extended 的思考预算 */
  paramThinkingBudget: number | undefined
  /** Gemini thinkingConfig.includeThoughts */
  paramIncludeThoughts: 'unset' | 'on' | 'off'
  /** Anthropic：unset=默认保留，on=显式保留，off=合并到顶层 system */
  paramMidConversationSystem: 'unset' | 'on' | 'off'
  /** 分协议 base_url 覆盖（proto → url；空串=不覆盖） */
  protocolBaseUrls: Record<string, string>
  /** Codex：auth.json 原文（仅传输用，不展示回读） */
  auth_json: string
  /** 余额查询适配器（extra.balance.adapter） */
  balanceAdapter: BalanceAdapterId
  /** 云厂商 AccessKey ID / SecretId（extra.balance.access_key_id） */
  balanceAccessKeyId: string
  /** 云厂商地域（extra.balance.region） */
  balanceRegion: string
  balanceUrl: string
  balanceHeader: string
  balancePrefix: string
  balanceAmountPath: string
  balanceCurrency: string
  balanceCurrencyPath: string
  balanceTotalPath: string
  balanceUsedPath: string
  balanceResetPath: string
  /** 余额查询独立凭证（仅传输用，不展示回读） */
  balance_key: string
  hasBalanceKey: boolean
  clearBalanceKey: boolean
  hasOauth: boolean
  oauthAccountId: string
  oauthExpiresAt: string
  /** Codex 传输方式（extra.codex_transport；auto=WS 优先，失败回落 HTTP） */
  codexTransport: 'auto' | 'ws' | 'http'
  /** Codex 指纹模拟开关（extra.codex_fingerprint；预设开启） */
  codexFingerprint: boolean
  /** Codex 自定义 User-Agent（留空=内置预设） */
  codexUserAgent: string
  /** Devin：CLI 环境模拟开关（extra.cli_emulation；预设开启） */
  cliEmulation: boolean
  /** Devin：是否注入 <system_info>（空串=不注入） */
  systemInfoEnabled: boolean
  /** Devin：system_info 模板（支持 {变量}） */
  systemInfoTemplate: string
}

function defaultForm(): FormState {
  return {
    name: '',
    kind: '',
    base_url: '',
    api_key: '',
    hasApiKey: false,
    clearKey: false,
    protocols: [],
    protocolPriority: [...DEFAULT_PRIORITY],
    timeout_ms: 300000,
    breaker_threshold: 5,
    autoDisable: true,
    probe_model: '',
    enabled: true,
    use_proxy: false,
    proxy_id: '',
    overrides: {},
    media_base_url: '',
    capStream: 'unset',
    capTools: 'unset',
    capVision: 'unset',
    capMaxContext: undefined,
    model_sync: 'manual',
    model_exclude: [],
    protocolBaseUrls: {},
    paramThinkingStyle: '',
    paramEffortField: '',
    paramStrip: [],
    paramMaxTokensField: '',
    paramThinkingBudget: undefined,
    paramIncludeThoughts: 'unset',
    paramMidConversationSystem: 'unset',
    auth_json: '',
    balanceAdapter: 'auto',
    balanceAccessKeyId: '',
    balanceRegion: 'ap-guangzhou',
    balanceUrl: '',
    balanceHeader: 'Authorization',
    balancePrefix: 'Bearer ',
    balanceAmountPath: '',
    balanceCurrency: '',
    balanceCurrencyPath: '',
    balanceTotalPath: '',
    balanceUsedPath: '',
    balanceResetPath: '',
    balance_key: '',
    hasBalanceKey: false,
    clearBalanceKey: false,
    hasOauth: false,
    oauthAccountId: '',
    oauthExpiresAt: '',
    codexTransport: 'auto',
    codexFingerprint: true,
    codexUserAgent: '',
    cliEmulation: true,
    systemInfoEnabled: true,
    systemInfoTemplate: DEVIN_DEFAULT_SYSTEM_INFO,
  }
}

const isCodex = computed(() => form.kind === 'codex')
const oauthRefreshing = ref(false)
/** codex 预填提示每次弹窗只提示一次 */
const codexTipShown = ref(false)

// ---- Devin 渠道：CLI PKCE 无头授权（verifier 仅暂存内存，兑换后即弃） ----
const isDevin = computed(() => form.kind === 'devin')
/** system_info 变量提示文案（{cwd} {platform} …） */
const systemInfoVarHint = computed(() =>
  DEVIN_SYSTEM_INFO_VARS.map((v) => '{' + v + '}').join(' '),
)
const devinPkce = ref<{ state: string; code_verifier: string } | null>(null)
const devinCode = ref('')
const devinAuthLoading = ref(false)
const devinExchangeLoading = ref(false)
/** devin 预填提示每次弹窗只提示一次 */
const devinTipShown = ref(false)

/** 第一步：生成 PKCE 会话并在新窗口打开 Devin 授权页 */
async function devinStartAuth() {
  devinAuthLoading.value = true
  try {
    const r = await upstreamApi.devinPkceStart()
    devinPkce.value = { state: r.state, code_verifier: r.code_verifier }
    if (!isSafeExternalUrl(r.authorize_url)) {
      ElMessage.error('授权地址非法（仅允许 HTTPS）')
      return
    }
    window.open(r.authorize_url, '_blank', 'noopener,noreferrer')
    ElMessage.info('已在新窗口打开 Devin 授权页；完成授权后把页面给出的授权码粘贴回来兑换')
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    devinAuthLoading.value = false
  }
}

/** 第二步：授权码 + verifier 兑换 session token 并填入 API Key */
async function devinExchange() {
  if (!devinPkce.value) {
    ElMessage.warning('请先点击「开始授权」')
    return
  }
  const code = devinCode.value.trim()
  if (!code) return
  devinExchangeLoading.value = true
  try {
    const r = await upstreamApi.devinPkceExchange({
      code,
      code_verifier: devinPkce.value.code_verifier,
      base_url: form.base_url.trim() || undefined,
    })
    form.api_key = r.token
    devinCode.value = ''
    devinPkce.value = null
    ElMessage.success('兑换成功，session token 已填入 API Key（保存后加密存储）')
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    devinExchangeLoading.value = false
  }
}

/** auth.json 简单预检：非空但无法解析为含 tokens 的 JSON 时提示（不阻断提交） */
const authJsonInvalid = computed(() => {
  const t = form.auth_json.trim()
  if (!t) return false
  try {
    const obj = JSON.parse(t)
    return !obj || typeof obj !== 'object' || !('tokens' in obj)
  } catch {
    return true
  }
})

// ---- 移动端：label 顶部对齐，弹窗可读性更好 ----
const { isMobile } = useBreakpoint()
const labelPosition = computed<'right' | 'top'>(() => (isMobile.value ? 'top' : 'right'))

// ---- 模型与路由（编辑态） ----
const modelsLoading = ref(false)
const syncing = ref(false)
const modelItems = ref<UpstreamModelItem[]>([])
const selectedModels = ref<string[]>([])
const modelsFetchedAt = ref('')
const modelsError = ref('')
const configuredError = ref('')
/** 打开弹窗时服务端已落库的同步模式，避免用未保存表单值触发 syncModels */
const persistedModelSync = ref<'manual' | 'auto'>('manual')
const usingCache = ref(false)
const syncReport = ref<ModelSyncReport | null>(null)
/** 模型名搜索 / 状态筛选 */
const modelSearch = ref('')
const modelStatusFilter = ref<'all' | 'new' | 'routed' | 'other'>('all')
/** 手动输入模型 ID：输入框与待生成路由的暂存列表 */
const manualInput = ref('')
const manualPending = ref<string[]>([])

/** 全部路由：用于列出/移除本上游已配置的模型（含改名路由的实际模型映射） */
const allRoutes = ref<RouteOut[]>([])
const routesLoading = ref(false)
const routesError = ref('')
const removingModel = ref('')
const restoringModel = ref('')

interface ConfiguredModel {
  /** 上游实际模型名（override_model 优先，否则为 model_pattern） */
  model: string
  /** 该模型对应的全部对外模型名 */
  patterns: string[]
  /** 与上游实际模型名不同的对外名称 */
  otherPatterns: string[]
  routeCount: number
  autoCount: number
  manualCount: number
}

const configuredModels = computed<ConfiguredModel[]>(() => {
  const byModel = new Map<string, RouteOut[]>()
  for (const r of allRoutes.value) {
    if (r.upstream_id !== editingId.value) continue
    const model = r.override_model?.trim() || r.model_pattern.trim()
    if (!model) continue
    const list = byModel.get(model)
    if (list) list.push(r)
    else byModel.set(model, [r])
  }
  return [...byModel.entries()]
    .map(([model, routes]) => {
      const patterns = [...new Set(routes.map((r) => r.model_pattern))]
      return {
        model,
        patterns,
        otherPatterns: patterns.filter((p) => p !== model),
        routeCount: routes.length,
        autoCount: routes.filter((r) => r.managed_by === 'auto').length,
        manualCount: routes.filter((r) => r.managed_by !== 'auto').length,
      }
    })
    .sort((a, b) => a.model.localeCompare(b.model))
})

/** 拉取路由表，刷新「已配置的模型」列表（模型路由可能在其他子页被修改） */
async function loadUpstreamRoutes(id = editingId.value) {
  if (!id) {
    allRoutes.value = []
    routesError.value = ''
    return
  }
  routesLoading.value = true
  routesError.value = ''
  configuredError.value = ''
  try {
    const all = await routeApi.list()
    if (editingId.value !== id) return
    allRoutes.value = all
  } catch (e) {
    if (editingId.value !== id) return
    routesError.value = errMsg(e)
  } finally {
    routesLoading.value = false
  }
}

/** 路由输出 → 批量替换请求项（保留 managed_by 等全部字段，只删除目标行） */
function routeOutToItem(r: RouteOut): RouteItem {
  return {
    model_pattern: r.model_pattern,
    upstream_id: r.upstream_id,
    override_model: r.override_model,
    priority: r.priority,
    weight: r.weight,
    enabled: r.enabled,
    retries: r.retries,
    retry_status_codes: [...r.retry_status_codes],
    lock_upstream: r.lock_upstream,
    sort_order: r.sort_order,
    managed_by: r.managed_by,
  }
}

/** 路由页有未保存草稿时禁止外部改线上路由，避免草稿保存时把本次删除/同步整表覆盖回去 */
function ensureRouteDraftsClean(): boolean {
  if (routeDirty.value > 0) {
    ElMessage.warning('模型路由页有未保存的改动，请先保存或放弃后再操作')
    return false
  }
  return true
}

/** 移除本上游已配置的模型（删除该模型在本上游的全部路由；自动托管/自动模式同步写入排除名单） */
async function removeConfiguredModel(g: ConfiguredModel) {
  if (removingModel.value || !ensureRouteDraftsClean()) return
  const needExclude = g.autoCount > 0 || form.model_sync === 'auto'
  const aliasText = g.otherPatterns.length ? `（对外名：${g.otherPatterns.join('、')}）` : ''
  const extra = needExclude ? '同时会加入排除名单，避免自动同步时重新创建。' : ''
  const dirtyNote = dirty.isDirty()
    ? needExclude
      ? '\n当前表单有未保存修改：本操作只保存排除名单（含其中未保存改动），名称 / Base URL / 同步策略等字段不会被保存。'
      : '\n当前表单有未保存修改：本操作只删除此模型的路由，不会保存表单中的未保存修改。'
    : ''
  try {
    await ElMessageBox.confirm(
      `将移除本上游的模型「${g.model}」${aliasText}及对应 ${g.routeCount} 条路由，该模型不再通过此上游提供服务。${extra}${dirtyNote}确定继续？`,
      '移除模型',
      { type: 'warning', confirmButtonText: '移除', cancelButtonText: '取消' },
    )
  } catch {
    return
  }
  const wasDirty = dirty.isDirty()
  removingModel.value = g.model
  configuredError.value = ''
  try {
    if (needExclude && !form.model_exclude.includes(g.model)) {
      const nextExclude = [...form.model_exclude, g.model]
      // 只落库排除名单，不把名称/Base URL/同步策略等未保存表单字段顺手保存
      await upstreamApi.update(editingId.value, { model_exclude: nextExclude })
      form.model_exclude = nextExclude
    }
    const all = await routeApi.list()
    const remaining = all.filter(
      (r) =>
        !(
          r.upstream_id === editingId.value &&
          (r.override_model?.trim() || r.model_pattern.trim()) === g.model
        ),
    )
    if (remaining.length !== all.length) {
      await routeApi.replaceAll(remaining.map(routeOutToItem))
      bumpRouteRevision()
    }
    // 仅同步了排除名单时清除脏标记；若操作前已有其它未保存修改则保持提示
    if (!wasDirty) dirty.snapshot()
    ElMessage.success(needExclude ? '已移除模型并加入排除名单' : '已移除模型')
    await Promise.all([fetchModels(), loadUpstreamRoutes()])
    emit('saved')
  } catch (e) {
    configuredError.value = errMsg(e)
  } finally {
    removingModel.value = ''
  }
}

/** 把自动同步排除的模型放回可用列表；服务端为自动模式时立即同步生成托管路由 */
async function restoreExcludedModel(name: string) {
  if (restoringModel.value) return
  const willSync = persistedModelSync.value === 'auto'
  if (willSync && !ensureRouteDraftsClean()) return
  const dirtyNote = dirty.isDirty()
    ? '\n当前表单有未保存修改：本操作只保存排除名单（含其中未保存改动），名称 / Base URL / 同步策略等字段不会被保存。'
    : ''
  try {
    await ElMessageBox.confirm(
      `将把「${name}」从排除名单移出${willSync ? '并立即同步（重新创建托管路由）' : ''}。${dirtyNote}确定继续？`,
      '恢复模型',
      { type: 'info', confirmButtonText: '恢复', cancelButtonText: '取消' },
    )
  } catch {
    return
  }
  const wasDirty = dirty.isDirty()
  restoringModel.value = name
  configuredError.value = ''
  try {
    const nextExclude = form.model_exclude.filter((m) => m !== name)
    await upstreamApi.update(editingId.value, { model_exclude: nextExclude })
    form.model_exclude = nextExclude
    if (willSync) {
      syncReport.value = await upstreamApi.syncModels(editingId.value)
      bumpRouteRevision()
    }
    if (!wasDirty) dirty.snapshot()
    await Promise.all([fetchModels(), loadUpstreamRoutes()])
    emit('saved')
  } catch (e) {
    configuredError.value = errMsg(e)
  } finally {
    restoringModel.value = ''
  }
}

/** 搜索 + 状态筛选后的展示列表 */
const filteredItems = computed(() => {
  let list = modelItems.value
  const q = modelSearch.value.trim().toLowerCase()
  if (q) list = list.filter((m) => m.name.toLowerCase().includes(q))
  if (!usingCache.value && modelStatusFilter.value !== 'all') {
    list = list.filter((m) => {
      if (modelStatusFilter.value === 'new') return m.status === 'new'
      if (modelStatusFilter.value === 'routed') return m.status === 'routed_manual' || m.status === 'routed_auto'
      return m.status === 'routed_other' || m.status === 'excluded'
    })
  }
  return list
})

const modelStatsText = computed(() => {
  const total = modelItems.value.length
  if (!total) return ''
  if (usingCache.value) return `共 ${total} 个（缓存）`
  const n = modelItems.value.filter((m) => m.status === 'new').length
  return `共 ${total} · 未路由 ${n}`
})

/** 勾选禁用判定与原因（auto 模式全禁，由同步策略管理） */
function rowDisabled(it: UpstreamModelItem): boolean {
  return form.model_sync === 'auto' || it.status !== 'new'
}
function rowDisabledReason(it: UpstreamModelItem): string {
  if (form.model_sync === 'auto') return '自动模式下由同步策略管理，无需勾选'
  const map: Record<UpstreamModelItem['status'], string> = {
    new: '',
    routed_manual: '已有本上游手动路由',
    routed_auto: '已有本上游自动托管路由',
    routed_other: '已被其他上游路由占用',
    excluded: '在排除名单内（同步时跳过）',
  }
  return map[it.status]
}

/** 手动输入解析：逗号/空格/换行/中英文分号分隔；去空白去重，已在列表中的直接勾选或跳过 */
function addManualModels() {
  const parts = manualInput.value
    .split(/[\s,，;；]+/)
    .map((s) => s.trim())
    .filter(Boolean)
  if (!parts.length) return
  let added = 0
  let selected = 0
  let existed = 0
  for (const name of parts) {
    if (manualPending.value.includes(name)) {
      existed++
      continue
    }
    const item = modelItems.value.find((m) => m.name === name)
    if (item && item.status === 'new' && form.model_sync !== 'auto') {
      if (!selectedModels.value.includes(name)) {
        selectedModels.value.push(name)
        selected++
      } else {
        existed++
      }
      continue
    }
    if (item) {
      existed++
      continue
    }
    manualPending.value.push(name)
    added++
  }
  manualInput.value = ''
  const msgs: string[] = []
  if (added) msgs.push(`已添加 ${added} 个待生成`)
  if (selected) msgs.push(`已在列表中勾选 ${selected} 个`)
  if (existed) msgs.push(`${existed} 个已存在或重复，已跳过`)
  if (msgs.length) {
    ElMessage({ type: added || selected ? 'success' : 'info', message: msgs.join('；') })
  }
}

function removeManual(name: string) {
  manualPending.value = manualPending.value.filter((m) => m !== name)
}

/** 手动输入的模型直接生成路由（立即写入服务端） */
async function submitManual() {
  if (!manualPending.value.length || syncing.value) return
  syncing.value = true
  modelsError.value = ''
  try {
    syncReport.value = await upstreamApi.addModelRoutes(editingId.value, [...manualPending.value])
    manualPending.value = []
    await Promise.all([fetchModels(), loadUpstreamRoutes()])
    emit('saved')
  } catch (e) {
    modelsError.value = errMsg(e)
  } finally {
    syncing.value = false
  }
}

const newModelNames = computed(() =>
  modelItems.value.filter((m) => m.status === 'new').map((m) => m.name),
)

const syncReportText = computed(() => {
  const r = syncReport.value
  if (!r) return ''
  const parts: string[] = []
  if (r.added.length) parts.push(`新增 ${r.added.length}`)
  if (r.removed.length) parts.push(`移除 ${r.removed.length}`)
  parts.push(`保留 ${r.kept}`)
  if (r.excluded) parts.push(`排除 ${r.excluded}`)
  if (r.skipped.length) parts.push(`跳过（已有路由）${r.skipped.length}`)
  return `操作完成：${parts.join(' · ')}`
})

function resetModels(upstream?: UpstreamOut) {
  modelsError.value = ''
  selectedModels.value = []
  syncReport.value = null
  modelsFetchedAt.value = upstream?.models_fetched_at ?? ''
  const cache = upstream?.models_cache ?? []
  if (cache.length) {
    modelItems.value = cache.map((name) => ({ name, status: 'new' as const }))
    usingCache.value = true
  } else {
    modelItems.value = []
    usingCache.value = false
  }
}

async function fetchModels() {
  modelsLoading.value = true
  modelsError.value = ''
  try {
    const resp = await upstreamApi.fetchModels(editingId.value)
    modelItems.value = resp.items
    modelsFetchedAt.value = resp.fetched_at
    usingCache.value = false
    selectedModels.value = []
  } catch (e) {
    modelsError.value = errMsg(e)
  } finally {
    modelsLoading.value = false
  }
}

async function syncNow() {
  if (syncing.value || !ensureRouteDraftsClean()) return
  // 立即同步会先把当前表单的同步策略/排除名单等落库，脏表单时提前明示
  if (dirty.isDirty()) {
    try {
      await ElMessageBox.confirm(
        '立即同步将先保存当前的名称 / Base URL / 同步策略 / 排除名单，再执行全量对账。继续？',
        '立即同步',
        { type: 'info', confirmButtonText: '继续同步', cancelButtonText: '取消' },
      )
    } catch {
      return
    }
  }
  syncing.value = true
  modelsError.value = ''
  try {
    // 先把当前策略/排除落库，再对账（报告基于最新配置）
    await upstreamApi.update(editingId.value, {
      name: form.name.trim(),
      base_url: form.base_url.trim(),
      model_sync: form.model_sync,
      model_exclude: [...form.model_exclude],
    })
    persistedModelSync.value = form.model_sync === 'auto' ? 'auto' : 'manual'
    syncReport.value = await upstreamApi.syncModels(editingId.value)
    bumpRouteRevision()
    await Promise.all([fetchModels(), loadUpstreamRoutes()])
    emit('saved')
  } catch (e) {
    modelsError.value = errMsg(e)
  } finally {
    syncing.value = false
  }
}

async function addSelected() {
  if (!selectedModels.value.length || !ensureRouteDraftsClean()) return
  syncing.value = true
  modelsError.value = ''
  try {
    syncReport.value = await upstreamApi.addModelRoutes(editingId.value, selectedModels.value)
    bumpRouteRevision()
    await Promise.all([fetchModels(), loadUpstreamRoutes()])
    emit('saved')
  } catch (e) {
    modelsError.value = errMsg(e)
  } finally {
    syncing.value = false
  }
}

const form = reactive<FormState>(defaultForm())

/** 云厂商余额适配器（需要 AK/SK 签名，不复用推理 Key） */
const CLOUD_BALANCE_ADAPTERS: BalanceAdapterId[] = [
  'aliyun',
  'aliyun_tokenplan',
  'baidu',
  'tencent',
  'tencent_tokenplan',
  'volcengine',
]

/** 当前生效适配器：auto 时按 kind + base_url 推导（与后端规则一致） */
const effectiveBalanceAdapter = computed<BalanceAdapterId>(() => {
  if (form.balanceAdapter !== 'auto') return form.balanceAdapter
  const kind = form.kind.trim().toLowerCase()
  const base = form.base_url.trim().toLowerCase()
  const tokenPlan = /token-plan|tokenplan|\/plan\//.test(base)
  if (kind === 'aliyun') return tokenPlan ? 'aliyun_tokenplan' : 'aliyun'
  if (kind === 'baidu') return 'baidu'
  if (kind === 'tencent') return tokenPlan ? 'tencent_tokenplan' : 'tencent'
  if (kind === 'volcano') return 'volcengine'
  return 'auto'
})
const isCloudBalance = computed(() => CLOUD_BALANCE_ADAPTERS.includes(effectiveBalanceAdapter.value))
const needsTencentRegion = computed(() => effectiveBalanceAdapter.value === 'tencent_tokenplan')

/** 编辑时的原始 extra 快照：buildExtra 在其上合并表单管辖区字段，其余键（如
 *  protocol_base_urls）原样保留，避免保存即丢键 */
const extraSnapshot = ref<UpstreamExtra>({})

/** 脏表单防丢：Esc/X/取消关闭前二次确认（模型区勾选与手动输入也计入未保存意图） */
const dirty = useDirtyGuard(() => ({ form, sel: selectedModels.value, pend: manualPending.value }))
const { routeDirty } = useModelBadges()

function onBeforeClose(done: () => void) {
  dirty.confirmClose(done)
}

function onCancel() {
  dirty.confirmThen(() => {
    visible.value = false
  })
}

/** 关闭后兜底清理敏感字段（取消路径不经 submit 清理） */
function onClosed() {
  lastTest.value = null
  form.api_key = ''
  form.auth_json = ''
  form.balance_key = ''
  form.balanceAccessKeyId = ''
}

const standardSelected = computed<ProtocolName[]>(() =>
  STANDARD_PROTOCOLS.filter((p) => form.protocols.includes(p)),
)

/** 分协议地址编辑行：已选标准协议 ∪ 已有覆盖值的协议 */
const pbuProtocols = computed<ProtocolName[]>(() => {
  const set = new Set<ProtocolName>(standardSelected.value)
  for (const k of Object.keys(form.protocolBaseUrls)) {
    if (form.protocolBaseUrls[k]?.trim()) set.add(k as ProtocolName)
  }
  return STANDARD_PROTOCOLS.filter((p) => set.has(p))
})

/**
 * 百炼共享域名助手：阿里云百炼共享域名（dashscope.aliyuncs.com 等）自 2026-09-30 起不再
 * 迭代新特性，建议迁移到业务空间专属域名 {WorkspaceId}.{region}.maas.aliyuncs.com。
 * 模板来自后端预设（presets.rs workspace_domain），此处只做渲染与回填。
 */
const SHARED_DASHSCOPE_HOSTS = [
  'dashscope.aliyuncs.com',
  'dashscope-intl.aliyuncs.com',
  'dashscope-us.aliyuncs.com',
  'cn-hongkong.dashscope.aliyuncs.com',
]

/** 当前 base_url 是否仍为百炼共享域名（Token Plan / 专属域名不再提示） */
const isSharedDashscope = computed(() => {
  try {
    return SHARED_DASHSCOPE_HOSTS.includes(new URL(form.base_url).hostname)
  } catch {
    return false
  }
})

/** 专属域名模板：按 kind 匹配预设（当前仅阿里云百炼提供） */
const workspaceDomain = computed<WorkspaceDomain | null>(
  () =>
    props.presets?.find((p) => p.kind === form.kind && p.workspace_domain)?.workspace_domain ?? null,
)

/** 统一域名模板（千问AI平台；无需参数） */
const unifiedDomain = computed<UnifiedDomain | null>(
  () =>
    props.presets?.find((p) => p.kind === form.kind && p.unified_domain)?.unified_domain ?? null,
)

const wsId = ref('')
const wsRegion = ref('')

/** 一键改用统一域名（maas.qianwenaiapi.com，百炼 API Key 通用，无需 Workspace ID） */
function applyUnifiedDomain() {
  const uni = unifiedDomain.value
  if (!uni) return
  form.base_url = uni.base_url
  if (uni.media_base_url) form.media_base_url = uni.media_base_url
  for (const [proto, url] of Object.entries(uni.protocol_base_urls)) {
    form.protocolBaseUrls[proto] = url
  }
  ElMessage.success(`已改用 ${uni.label}（百炼 API Key 通用），请确认后保存`)
}

/** 把 Workspace ID + 地域渲染进 Base URL / 媒体地址 / 分协议地址（提交前仍可手动调整） */
function applyWorkspaceDomain() {
  const tpl = workspaceDomain.value
  if (!tpl) return
  const id = wsId.value.trim()
  if (!/^[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?$/.test(id)) {
    ElMessage.warning('Workspace ID 非法：仅字母、数字与连字符，长度 1-63，首尾不能是连字符')
    return
  }
  if (!wsRegion.value) {
    ElMessage.warning('请选择地域')
    return
  }
  const render = (s: string) =>
    s.split('{workspaceId}').join(id).split('{region}').join(wsRegion.value)
  form.base_url = render(tpl.base_url)
  if (tpl.media_base_url) form.media_base_url = render(tpl.media_base_url)
  for (const [proto, t] of Object.entries(tpl.protocol_base_urls)) {
    form.protocolBaseUrls[proto] = render(t)
  }
  ElMessage.success('已填入业务空间专属域名，请确认后保存')
}

function computePriority(selected: ProtocolName[], base?: ProtocolName[]): ProtocolName[] {
  const selSet = new Set(selected)
  const baseArr: ProtocolName[] = base?.length ? base : [...DEFAULT_PRIORITY]
  const idx = (arr: ProtocolName[]) => (p: ProtocolName) => {
    const i = arr.indexOf(p)
    return i === -1 ? arr.length : i
  }
  const selOrdered = STANDARD_PROTOCOLS.filter((p) => selSet.has(p)).sort(
    (a, b) => idx(baseArr)(a) - idx(baseArr)(b),
  )
  const unselOrdered = STANDARD_PROTOCOLS.filter((p) => !selSet.has(p)).sort(
    (a, b) => idx(DEFAULT_PRIORITY)(a) - idx(DEFAULT_PRIORITY)(b),
  )
  return [...selOrdered, ...unselOrdered]
}

watch(
  () => [...form.protocols],
  () => {
    form.protocolPriority = computePriority(form.protocols, form.protocolPriority)
  },
)

// 切到 codex：预填官方后端地址与 Responses 协议（可改）；切走不回滚用户已改内容
watch(
  () => form.kind,
  (k) => {
    if (k === 'codex') {
      let prefilled = false
      if (!form.base_url.trim() || form.base_url === CODEX_DEFAULT_BASE_URL) {
        if (form.base_url !== CODEX_DEFAULT_BASE_URL) prefilled = true
        form.base_url = CODEX_DEFAULT_BASE_URL
      }
      if (!form.protocols.length) {
        form.protocols = ['openai_responses']
        prefilled = true
      }
      if (prefilled && !codexTipShown.value) {
        codexTipShown.value = true
        ElMessage.info('已预填 Codex 官方后端地址与 Responses 协议，可按需修改')
      }
    }
    // 切到 devin：预填官方基址与 Responses 协议（openai_responses 优先）
    if (k === 'devin') {
      let prefilled = false
      if (!form.base_url.trim() || form.base_url === DEVIN_DEFAULT_BASE_URL) {
        if (form.base_url !== DEVIN_DEFAULT_BASE_URL) prefilled = true
        form.base_url = DEVIN_DEFAULT_BASE_URL
      }
      if (!form.protocols.length) {
        form.protocols = ['openai_responses']
        prefilled = true
      }
      if (prefilled && !devinTipShown.value) {
        devinTipShown.value = true
        ElMessage.info('已预填 Devin 官方基址与 Responses 协议，可按需修改')
      }
    }
  },
)

async function refreshOAuth() {
  oauthRefreshing.value = true
  try {
    const r = await upstreamApi.refreshOAuth(editingId.value)
    ElMessage.success(`令牌已刷新（账号 ${r.account_id}）`)
    emit('saved')
  } catch (e) {
    ElMessage.error(errMsg(e))
  } finally {
    oauthRefreshing.value = false
  }
}

const rules: FormRules = {
  name: [{ required: true, message: '请输入上游名称', trigger: 'blur' }],
  base_url: [
    { required: true, message: '请输入 base_url', trigger: 'blur' },
    {
      validator: (_r, v: string, cb) => {
        if (!v) return cb()
        if (!/^https?:\/\/.+/i.test(v)) return cb(new Error('请输入合法的 URL（http/https）'))
        cb()
      },
      trigger: 'blur',
    },
  ],
  protocols: [{ type: 'array', required: true, message: '请至少选择一个协议', trigger: 'change' }],
}

function open(upstream?: UpstreamOut) {
  isEdit.value = !!upstream
  editingId.value = upstream?.id ?? ''
  persistedModelSync.value = 'manual'
  advancedOpen.value = []
  const base = defaultForm()
  if (upstream) {
    base.name = upstream.name
    base.kind = upstream.kind
    base.base_url = upstream.base_url
    base.hasApiKey = upstream.has_api_key
    base.protocols = [...upstream.protocols]
    base.protocolPriority = computePriority(upstream.protocols, upstream.extra?.protocol_priority)
    base.timeout_ms = upstream.timeout_ms
    base.breaker_threshold = upstream.breaker_threshold
    base.autoDisable = upstream.extra?.auto_disable !== false
    base.probe_model = upstream.probe_model ?? ''
    base.enabled = upstream.enabled
    base.use_proxy = upstream.use_proxy
    base.proxy_id = upstream.proxy_id ?? ''
    base.overrides = upstream.extra?.overrides ? JSON.parse(JSON.stringify(upstream.extra.overrides)) : {}
    base.media_base_url = upstream.extra?.media_base_url ?? ''
    const caps = upstream.extra?.capabilities
    base.capStream = caps?.stream === true ? 'on' : caps?.stream === false ? 'off' : 'unset'
    base.capTools = caps?.tools === true ? 'on' : caps?.tools === false ? 'off' : 'unset'
    base.capVision = caps?.vision === true ? 'on' : caps?.vision === false ? 'off' : 'unset'
    base.capMaxContext = caps?.max_context ?? undefined
    base.model_sync = upstream.model_sync ?? 'manual'
    persistedModelSync.value = base.model_sync === 'auto' ? 'auto' : 'manual'
    base.model_exclude = [...(upstream.model_exclude ?? [])]
    const pbu = upstream.extra?.protocol_base_urls ?? {}
    base.protocolBaseUrls = Object.fromEntries(
      Object.entries(pbu).map(([k, v]) => [k, String(v ?? '')]),
    )
    // 渠道参数整形（extra.params）
    const ps = upstream.extra?.params
    base.paramThinkingStyle = (ps?.thinking_style as '' | NonNullable<ParamStyle['thinking_style']>) ?? ''
    base.paramEffortField = ps?.effort_field ?? ''
    base.paramStrip = [...(ps?.strip ?? [])]
    base.paramMaxTokensField = (ps?.max_tokens_field as '' | 'max_tokens' | 'max_completion_tokens') ?? ''
    base.paramThinkingBudget = ps?.thinking_budget ?? undefined
    base.paramIncludeThoughts =
      ps?.include_thoughts === true ? 'on' : ps?.include_thoughts === false ? 'off' : 'unset'
    base.paramMidConversationSystem =
      ps?.mid_conversation_system === true
        ? 'on'
        : ps?.mid_conversation_system === false
          ? 'off'
          : 'unset'
    base.hasOauth = upstream.has_oauth
    base.oauthAccountId = upstream.oauth_account_id ?? ''
    base.oauthExpiresAt = upstream.oauth_expires_at ?? ''
    base.codexTransport = upstream.extra?.codex_transport ?? 'auto'
    const fp = upstream.extra?.codex_fingerprint
    base.codexFingerprint = fp === false ? false : (fp?.enabled ?? true)
    base.codexUserAgent = (fp && typeof fp === 'object' ? fp.user_agent : '') ?? ''
    // Devin CLI 环境模拟：cli_emulation 默认开；system_info 缺省为官方模板、空串=不注入
    base.cliEmulation = upstream.extra?.cli_emulation !== false
    const si = upstream.extra?.system_info
    const siTpl = typeof si === 'object' && si ? (si.template ?? '') : '' 
    if (si === false || (typeof si === 'string' && !si.trim())) {
      base.systemInfoEnabled = false
      base.systemInfoTemplate = DEVIN_DEFAULT_SYSTEM_INFO
    } else {
      base.systemInfoEnabled = true
      base.systemInfoTemplate = siTpl || DEVIN_DEFAULT_SYSTEM_INFO
    }
    const bc = upstream.extra?.balance
    const rawAdapter = bc?.adapter as string | undefined
    const ba =
      rawAdapter === 'moonshot'
        ? 'kimi'
        : rawAdapter === 'volcano'
          ? 'volcengine'
          : rawAdapter
    base.balanceAdapter = (ba as BalanceAdapterId) ?? 'auto'
    base.balanceAccessKeyId = bc?.access_key_id ?? ''
    base.balanceRegion = bc?.region || 'ap-guangzhou'
    base.balanceUrl = bc?.url ?? ''
    base.balanceHeader = bc?.header ?? 'Authorization'
    base.balancePrefix = bc?.prefix ?? 'Bearer '
    base.balanceAmountPath = bc?.amount_path ?? ''
    base.balanceCurrency = bc?.currency ?? ''
    base.balanceCurrencyPath = bc?.currency_path ?? ''
    base.balanceTotalPath = bc?.total_path ?? ''
    base.balanceUsedPath = bc?.used_path ?? ''
    base.balanceResetPath = bc?.reset_at_path ?? ''
    base.hasBalanceKey = upstream.has_balance_key
  }
  Object.assign(form, base)
  balanceOpen.value =
    !!upstream &&
    (upstream.has_balance_key ||
      (base.balanceAdapter !== 'auto' && base.balanceAdapter !== 'off') ||
      !!base.balanceAccessKeyId)
  extraSnapshot.value = upstream?.extra
    ? JSON.parse(JSON.stringify(upstream.extra))
    : {}
  resetModels(upstream)
  void loadUpstreamRoutes(upstream?.id ?? '')
  // 模型区交互态与提示复位
  modelSearch.value = ''
  modelStatusFilter.value = 'all'
  manualInput.value = ''
  manualPending.value = []
  lastTest.value = null
  codexTipShown.value = false
  // 百炼专属域名助手：复位输入，地域默认取模板首个
  wsId.value = ''
  wsRegion.value = workspaceDomain.value?.regions[0]?.id ?? ''
  visible.value = true
  // 回填完成后记录脏检查基线
  dirty.snapshot()
}

function buildExtra(): UpstreamExtra {
  // 以快照为底（保留 protocol_base_urls 等表单未覆盖的键）；表单管辖区以表单为准：
  // overrides / protocol_priority / media_base_url / capabilities 覆盖或清除
  const extra: UpstreamExtra = JSON.parse(JSON.stringify(extraSnapshot.value ?? {}))
  delete extra.quota
  if (Object.keys(form.overrides).length) extra.overrides = form.overrides
  else delete extra.overrides
  const pbu = Object.fromEntries(
    Object.entries(form.protocolBaseUrls)
      .map(([k, v]) => [k, v.trim()] as const)
      .filter(([, v]) => v),
  )
  if (Object.keys(pbu).length) extra.protocol_base_urls = pbu
  else delete extra.protocol_base_urls
  extra.protocol_priority = [...form.protocolPriority]
  extra.media_base_url = form.media_base_url.trim() || null
  const tri = (v: 'unset' | 'on' | 'off') => (v === 'unset' ? null : v === 'on')
  const caps: NonNullable<UpstreamExtra['capabilities']> = {
    stream: tri(form.capStream),
    tools: tri(form.capTools),
    vision: tri(form.capVision),
    max_context: form.capMaxContext || null,
  }
  // 全部未设置则不写 capabilities 键（保持 extra 干净）
  if (caps.stream !== null || caps.tools !== null || caps.vision !== null || caps.max_context) {
    extra.capabilities = caps
  } else {
    delete extra.capabilities
  }
  // 渠道参数整形：以快照为底保留 UI 未管理的键，表单管辖区按表单覆盖/清除；
  // 全部未声明则不写键（不改写请求体）
  const ps: ParamStyle = JSON.parse(JSON.stringify(extraSnapshot.value?.params ?? {}))
  if (form.paramThinkingStyle) ps.thinking_style = form.paramThinkingStyle
  else delete ps.thinking_style
  const effortField = form.paramEffortField.trim()
  if (effortField) ps.effort_field = effortField
  else delete ps.effort_field
  const strip = form.paramStrip.map((v) => v.trim()).filter(Boolean)
  if (strip.length) ps.strip = strip
  else delete ps.strip
  if (form.paramMaxTokensField) ps.max_tokens_field = form.paramMaxTokensField
  else delete ps.max_tokens_field
  if (form.paramThinkingStyle === 'extended' && form.paramThinkingBudget) {
    ps.thinking_budget = form.paramThinkingBudget
  } else {
    delete ps.thinking_budget
  }
  if (form.paramIncludeThoughts !== 'unset') {
    ps.include_thoughts = form.paramIncludeThoughts === 'on'
  } else {
    delete ps.include_thoughts
  }
  if (form.paramMidConversationSystem !== 'unset') {
    ps.mid_conversation_system = form.paramMidConversationSystem === 'on'
  } else {
    delete ps.mid_conversation_system
  }
  if (Object.keys(ps).length) extra.params = ps
  else delete extra.params
  // 渠道自动禁用：开启=默认（不落 extra）；关闭写 false（该渠道永不自动禁用）
  if (form.autoDisable) delete extra.auto_disable
  else extra.auto_disable = false
  // Codex 传输方式：auto 为预设，不落 extra
  if (form.codexTransport && form.codexTransport !== 'auto') {
    extra.codex_transport = form.codexTransport
  } else {
    delete extra.codex_transport
  }
  // Codex 指纹模拟：开启且未自定义 UA = 预设，不落 extra；关闭写 false。
  // 保留快照里 UI 未管理的键（如 API 直配的 originator / simulate_body）。
  if (!form.codexFingerprint) {
    extra.codex_fingerprint = false
  } else {
    const prev = extraSnapshot.value?.codex_fingerprint
    const next: Record<string, unknown> = prev && typeof prev === 'object' ? { ...prev } : {}
    const ua = form.codexUserAgent.trim()
    if (ua) next.user_agent = ua
    else delete next.user_agent
    delete next.enabled
    if (Object.keys(next).length) extra.codex_fingerprint = next as never
    else delete extra.codex_fingerprint
  }
  // Devin CLI 环境模拟：开启=预设（不落 extra）；关闭写 false。
  // system_info 仅在非默认模板时落 extra（= 默认模板用后端内置，留空串=不注入）。
  if (form.kind === 'devin') {
    if (form.cliEmulation) delete extra.cli_emulation
    else extra.cli_emulation = false
    if (!form.systemInfoEnabled || !form.systemInfoTemplate.trim()) {
      extra.system_info = ''
    } else if (form.systemInfoTemplate === DEVIN_DEFAULT_SYSTEM_INFO) {
      delete extra.system_info
    } else {
      extra.system_info = form.systemInfoTemplate
    }
  }
  // 余额/额度：auto 通常不落键；云厂商 auto 需保留非敏感 access_key_id / region。
  // off/具体适配器落 adapter；custom 附带映射字段；云适配器附带 access_key_id。
  if (form.balanceAdapter === 'auto') {
    if (isCloudBalance.value) {
      const bc: BalanceConfig = {}
      if (form.balanceAccessKeyId.trim()) bc.access_key_id = form.balanceAccessKeyId.trim()
      if (needsTencentRegion.value) bc.region = form.balanceRegion || 'ap-guangzhou'
      if (Object.keys(bc).length) extra.balance = bc
      else delete extra.balance
    } else {
      delete extra.balance
    }
  } else {
    const prev = (extraSnapshot.value?.balance ?? {}) as BalanceConfig
    const bc: BalanceConfig = JSON.parse(JSON.stringify(prev))
    bc.adapter = form.balanceAdapter
    if (form.balanceAdapter === 'custom') {
      delete bc.access_key_id
      delete bc.region
      bc.url = form.balanceUrl.trim() || null
      bc.header = form.balanceHeader.trim()
      bc.prefix = form.balancePrefix
      bc.amount_path = form.balanceAmountPath.trim() || null
      bc.currency = form.balanceCurrency.trim() || null
      bc.currency_path = form.balanceCurrencyPath.trim() || null
      bc.total_path = form.balanceTotalPath.trim() || null
      bc.used_path = form.balanceUsedPath.trim() || null
      bc.reset_at_path = form.balanceResetPath.trim() || null
    } else {
      delete bc.url
      delete bc.header
      delete bc.prefix
      delete bc.amount_path
      delete bc.currency
      delete bc.currency_path
      delete bc.total_path
      delete bc.used_path
      delete bc.reset_at_path
      if (isCloudBalance.value) {
        bc.access_key_id = form.balanceAccessKeyId.trim() || null
        if (needsTencentRegion.value) bc.region = form.balanceRegion || 'ap-guangzhou'
        else delete bc.region
      } else {
        delete bc.access_key_id
        delete bc.region
      }
    }
    extra.balance = bc
  }
  return extra
}

/** 自定义余额配置的行内错误提示（后端仍会二次校验） */
const balanceError = ref('')

// 用户修改任一元数据字段后即时清除旧的校验错误
watch(
  () => [
    form.balanceUrl,
    form.balanceAmountPath,
    form.balanceCurrency,
    form.balanceCurrencyPath,
    form.balanceAccessKeyId,
    form.balanceRegion,
  ],
  () => {
    balanceError.value = ''
  },
)

/** 余额配置前端必填校验（后端仍会二次校验）；失败时展开分区并聚焦字段 */
function validateBalance(): boolean {
  balanceError.value = ''
  let msg = ''
  let selector = ''
  if (form.balanceAdapter === 'custom') {
    if (!form.balanceUrl.trim()) {
      msg = '自定义余额端点缺少 URL'
      selector = '.balance-url-input input'
    } else if (!form.balanceAmountPath.trim()) {
      msg = '自定义余额端点缺少余额字段路径'
      selector = '.balance-amount-input input'
    } else if (!form.balanceCurrency.trim() && !form.balanceCurrencyPath.trim()) {
      msg = '自定义余额端点需填币种或币种路径'
      selector = '.balance-currency-input input'
    }
  } else if (isCloudBalance.value) {
    // auto 且用户未填写任何云凭证时视为未启用，不阻塞保存普通上游字段
    const cloudTouched =
      form.balanceAdapter !== 'auto' ||
      !!form.balanceAccessKeyId.trim() ||
      form.balance_key.trim().length > 0 ||
      form.clearBalanceKey
    if (cloudTouched) {
      if (!form.balanceAccessKeyId.trim()) {
        msg = '云厂商余额查询缺少 AccessKey ID / SecretId'
        selector = '.balance-ak-input input'
      } else {
        const hasSecret =
          (isEdit.value && form.hasBalanceKey && !form.clearBalanceKey) ||
          (!form.clearBalanceKey && form.balance_key.trim().length > 0)
        if (!hasSecret) {
          msg = '云厂商余额查询缺少 AccessKey Secret / SecretKey'
          selector = '.balance-secret-input input'
        }
      }
    }
  }
  if (!msg) return true
  balanceOpen.value = true
  balanceError.value = msg
  ElMessage.warning(msg)
  void nextTick(() => {
    scrollToSection('up-balance')
    // scrollToSection 会平滑滚动；聚焦用 preventScroll，避免抢滚动位置
    document.querySelector<HTMLInputElement>(selector)?.focus({ preventScroll: true })
  })
  return false
}

function buildBody(): UpstreamIn {
  const body: UpstreamIn = {
    name: form.name.trim(),
    base_url: form.base_url.trim(),
    kind: form.kind.trim() || null,
    protocols: form.protocols.length ? [...form.protocols] : null,
    enabled: form.enabled,
    timeout_ms: form.timeout_ms,
    breaker_threshold: form.breaker_threshold,
    probe_model: form.probe_model.trim() || null,
    use_proxy: form.use_proxy,
    proxy_id: form.use_proxy ? form.proxy_id || null : null,
    extra: buildExtra(),
    model_sync: form.model_sync,
    model_exclude: [...form.model_exclude],
  }
  // Codex：auth_json 掩码语义（未传保持 / 空串清除 / 其他覆盖）
  if (isCodex.value) {
    if (isEdit.value) {
      if (form.auth_json.trim()) body.auth_json = form.auth_json
    } else if (form.auth_json.trim()) {
      body.auth_json = form.auth_json
    }
  }
  if (isEdit.value) {
    if (form.clearKey) body.api_key = ''
    else if (form.api_key && form.api_key !== '***') body.api_key = form.api_key
    if (form.clearBalanceKey) body.clear_balance_key = true
    else if (form.balance_key && form.balance_key !== '***') body.balance_key = form.balance_key
  } else {
    if (form.api_key && form.api_key.trim()) body.api_key = form.api_key
    if (form.balance_key.trim()) body.balance_key = form.balance_key
  }
  return body
}

async function submit(afterTest = false) {
  if (!formRef.value || saving.value) return
  try {
    await formRef.value.validate()
  } catch {
    return
  }
  if (!validateBalance()) return
  saving.value = true
  lastTest.value = null
  try {
    const body = buildBody()
    let savedId = editingId.value
    if (isEdit.value) {
      await upstreamApi.update(editingId.value, body)
      if (!afterTest) ElMessage.success('上游已更新')
    } else {
      const created = await upstreamApi.create(body)
      savedId = created.id
      // 创建后转为编辑态：保存并测试可继续在同一弹窗内操作，二次保存走更新
      isEdit.value = true
      editingId.value = created.id
      form.hasApiKey = !!created.has_api_key || !!body.api_key || form.hasApiKey
      // 服务端可能补写 extra 键（默认值/指纹等）并写入 OAuth 状态：
      // 必须回填快照与 OAuth 字段，否则继续编辑再保存时 buildExtra 会以空快照重建而丢键。
      extraSnapshot.value = created.extra ? JSON.parse(JSON.stringify(created.extra)) : {}
      form.hasOauth = created.has_oauth
      form.oauthAccountId = created.oauth_account_id ?? ''
      form.oauthExpiresAt = created.oauth_expires_at ?? ''
      if (!afterTest) ElMessage.success('上游已创建')
    }
    persistedModelSync.value = body.model_sync === 'auto' ? 'auto' : 'manual'
    dirty.disarm()
    if (body.clear_balance_key) form.hasBalanceKey = false
    else if (body.balance_key) form.hasBalanceKey = true
    form.api_key = '' // 敏感字段用完即清
    form.auth_json = ''
    form.balance_key = ''
    emit('saved')

    if (!afterTest) {
      visible.value = false
      return
    }
    try {
      lastTest.value = await upstreamApi.test(savedId)
    } catch (e) {
      lastTest.value = { ok: false, latency_ms: 0, error: errMsg(e) }
    }
    // 抽屉可能停在底部：除顶部 alert 外再给一次即时反馈
    if (lastTest.value.ok) {
      ElMessage.success(`已保存 · 连通正常（${lastTest.value.latency_ms}ms）`)
    } else {
      ElMessage.error(`已保存，但连通测试失败${lastTest.value.error ? `：${lastTest.value.error}` : ''}`)
    }
  } catch (e) {
    ElMessage.error(errMsg(e))
    form.api_key = '' // 失败也清：避免已输入的新密钥长期驻留
    form.auth_json = ''
    form.balance_key = ''
  } finally {
    saving.value = false
  }
}

/** 抽屉内锚点跳转：滚动逻辑与其他表单弹窗共用 utils/scroll，这里只注入折叠分区展开 */
function scrollToSection(id: string) {
  void scrollToSectionBase(id, {
    before: () => {
      // 分区本身可折叠时先展开，避免只滚到标题、内容仍收着
      if (id === 'up-balance') balanceOpen.value = true
      if (id === 'up-advanced') advancedOpen.value = ['advanced']
    },
  })
}

defineExpose({ open })
</script>

<style scoped>
.test-alert {
  margin-bottom: 16px;
}
.api-key-block {
  width: 100%;
}
.api-key-row {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
}
.api-key-tag {
  flex-shrink: 0;
}
.api-key-input {
  flex: 1;
  min-width: 0;
}
.balance-error {
  margin-bottom: 12px;
}
.balance-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
  width: 100%;
}
.balance-grid-3 {
  grid-template-columns: repeat(3, minmax(0, 1fr));
}
@media (max-width: 640px) {
  .balance-grid,
  .balance-grid-3 {
    grid-template-columns: 1fr;
  }
}
.auth-json-warn {
  margin-top: 6px;
}
.kind-option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}
.kind-hint {
  font-size: var(--nx-font-caption);
  color: var(--nx-text-3);
}
.oauth-state {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  margin-bottom: 8px;
}
.caps-grid {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: 8px 12px;
  align-items: center;
  width: 100%;
}
.caps-label {
  font-size: var(--nx-font-small);
  color: var(--nx-text-3);
}
.models-block {
  width: 100%;
}
.pbu-block {
  width: 100%;
}
.ws-block {
  width: 100%;
}
.ws-row {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  margin: 8px 0;
}
.ws-id {
  flex: 1;
  min-width: 200px;
  max-width: 300px;
}
.ws-region {
  width: 200px;
}
.pbu-row {
  display: grid;
  grid-template-columns: 150px 1fr;
  gap: 10px;
  align-items: center;
  margin-bottom: 8px;
}
.pbu-label {
  font-size: var(--nx-font-small);
  color: var(--nx-text-2);
  text-align: right;
}
.models-toolbar {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  margin-bottom: 6px;
}
.model-search {
  width: 200px;
}
.model-filter {
  width: 150px;
}
.models-meta {
  margin-bottom: 8px;
  min-height: 18px;
}
.models-instant-hint {
  margin-top: 6px;
}
.configured-block {
  margin-bottom: var(--nx-space-3);
  padding: var(--nx-space-3);
  border: 1px solid var(--nx-card-subtle-border);
  border-radius: var(--nx-radius-md);
  background: var(--nx-card-subtle-bg);
}
.configured-head {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}
.configured-title {
  font-size: var(--nx-font-small);
  font-weight: 600;
  color: var(--nx-text);
}
.configured-head .spacer {
  flex: 1;
}
.configured-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.configured-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-width: 0;
  padding: 3px 0;
}
.configured-main {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  min-width: 0;
}
.configured-alias {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.configured-hint {
  margin-top: 6px;
}
.configured-error {
  padding: 2px 0;
}
.model-action {
  flex: none;
  margin-left: 0;
}
.model-copy {
  flex-shrink: 0;
  width: 24px;
  height: 24px;
  padding: 0;
  color: var(--nx-text-3);
  margin-left: auto;
  margin-right: 6px;
  border-radius: var(--nx-radius-sm);
}
.model-copy:hover {
  color: var(--nx-text);
  background: var(--nx-hover);
}
.manual-add {
  margin-top: 14px;
  border-top: 1px dashed var(--nx-border);
  padding-top: 10px;
}
.manual-add-head {
  display: flex;
  align-items: baseline;
  gap: 10px;
  flex-wrap: wrap;
  margin-bottom: 8px;
}
.manual-add-title {
  font-size: var(--nx-font-small);
  font-weight: 600;
  color: var(--nx-text);
}
.manual-add-row {
  display: flex;
  gap: 8px;
}
.manual-pending {
  margin-top: 10px;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px;
}
.manual-tag {
  margin-right: 2px;
}
.model-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 2px 0;
}
.model-check {
  margin-right: 0;
  min-width: 0;
}
.model-name {
  font-family: 'SFMono-Regular', Consolas, Menlo, monospace;
  font-size: var(--nx-font-caption);
  word-break: break-all;
}
.models-block .el-checkbox-group {
  max-height: 260px;
  overflow-y: auto;
  border: 1px solid var(--nx-border);
  border-radius: var(--nx-radius);
  padding: 6px 10px;
}
.cache-list {
  border: 1px dashed var(--nx-border);
  border-radius: var(--nx-radius);
  padding: 8px 10px;
}
.models-actions {
  margin-top: 10px;
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
/* 分区导航沿用全局 .nx-form-nav；这里只保留按钮的扁平外观 */
.nx-form-nav :deep(.el-button) {
  border: 1px solid transparent;
  background: transparent;
  color: var(--nx-text-2);
}
.nx-form-nav :deep(.el-button:hover) {
  border-color: var(--nx-border-subtle);
  background: var(--nx-surface);
  color: var(--nx-text);
}

/* 分区标题：去掉整行横线，改为带品牌色圆点的标题，降低长表单的分隔感 */
.form-anchor {
  height: 18px;
  margin: 28px 0 8px;
  border-top: 0;
  scroll-margin-top: 56px;
}
.form-anchor :deep(.el-divider__text) {
  display: inline-flex;
  align-items: center;
  padding: 0;
  background: transparent;
  color: var(--nx-text);
  font-size: var(--nx-font-title);
  font-weight: 600;
  line-height: 1.4;
}
.form-anchor :deep(.el-divider__text::before) {
  content: '';
  width: 6px;
  height: 6px;
  margin-right: 8px;
  border-radius: 50%;
  background: var(--nx-accent);
}
.form-anchor :deep(.el-button) {
  margin-left: 8px;
}
.test-alert {
  border-radius: var(--nx-radius-md);
}
.form-note {
  margin: 4px 0 8px 120px;
}
@media (max-width: 839px) {
  .form-note {
    margin-left: 0;
  }
  /* 手机触控：复制模型名图标按钮 ≥ 40px（--nx-touch） */
  .model-copy {
    width: var(--nx-touch);
    height: auto;
    min-height: var(--nx-touch);
  }
}
.anchor-toggle {
  margin-left: 8px;
}
</style>
