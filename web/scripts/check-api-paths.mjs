// 构建前自检（防回归）：API 路径前缀守卫。
//
// 背景：api/index.ts 中所有请求路径都已包含 /api 前缀（如 '/api/auth/login'），
// 而 axios 会把 baseURL 与 url 拼接（combineURLs）。若 apiBase() 返回 "/api"，
// 实际请求会变成 /api/api/... → 全站 404（v0.3.0 线上回归，0.3.1 修复）。
//
// 本脚本检查两类约束：
//   1) src/utils/base.ts 的 apiBase() 不得拼接 "api"（只能返回部署前缀）；
//   2) src/api/index.ts 中所有 http.get/post/put/delete/patch 的首个（路径）参数
//      必须以 '/api/' 开头，避免出现漏前缀/重复前缀的路径。
//      非字符串字面量的首个参数（跨模块拼接、变量等）跳过，不误报。
import { readFileSync } from 'node:fs'

const errors = []

const rel = (url) => url.pathname.replace(/^.*\/web\//, '')

// ---------------------------------------------------------------------------
// 1) apiBase() 只能返回部署前缀
// ---------------------------------------------------------------------------
const baseUrl = new URL('../src/utils/base.ts', import.meta.url)
const baseTs = readFileSync(baseUrl, 'utf8')

// 粗粒度但有效的守卫：检测 `${appBase()}api` / appBase() + 'api' 之类的拼接
if (/\$\{appBase\(\)\}\s*api|appBase\(\)\s*\+\s*['"]api/.test(baseTs)) {
  errors.push(
    `${rel(baseUrl)}: apiBase() 不得拼接 "api"：api/index.ts 的路径已含 /api 前缀，` +
      '会拼成 /api/api/... 导致全站 404。',
  )
}

// ---------------------------------------------------------------------------
// 2) api/index.ts 的请求路径必须以 /api/ 开头
// ---------------------------------------------------------------------------
const API_METHODS = new Set(['get', 'post', 'put', 'delete', 'patch', 'request'])
const IDENT_START = /[A-Za-z_$]/
const IDENT_PART = /[A-Za-z0-9_$]/

/** 跳过字符串 / 模板字面量，返回其结束后的下标（含 ${...} 插值嵌套） */
function skipLiteral(src, i) {
  const quote = src[i]
  i += 1
  while (i < src.length) {
    const c = src[i]
    if (c === '\\') {
      i += 2
      continue
    }
    if (c === quote) return i + 1
    if (quote === '`' && c === '$' && src[i + 1] === '{') {
      i = skipBalancedBraces(src, i + 1)
      continue
    }
    i += 1
  }
  return src.length
}

/** 从 '{' 开始跳过一段平衡的花括号（内部可能含字符串/模板），返回 '}' 之后的下标 */
function skipBalancedBraces(src, i) {
  let depth = 0
  while (i < src.length) {
    const c = src[i]
    if (c === "'" || c === '"' || c === '`') {
      i = skipLiteral(src, i)
      continue
    }
    if (c === '{') depth += 1
    else if (c === '}') {
      depth -= 1
      if (depth === 0) return i + 1
    }
    i += 1
  }
  return src.length
}

/** 跳过空白与注释，返回下一个有效字符的下标 */
function skipTrivia(src, i) {
  while (i < src.length) {
    const c = src[i]
    if (/\s/.test(c)) {
      i += 1
      continue
    }
    if (c === '/' && src[i + 1] === '/') {
      while (i < src.length && src[i] !== '\n') i += 1
      continue
    }
    if (c === '/' && src[i + 1] === '*') {
      const end = src.indexOf('*/', i + 2)
      i = end < 0 ? src.length : end + 2
      continue
    }
    break
  }
  return i
}

/** 跳过泛型实参 `<...>`（平衡计数，忽略 `=>` 里的 `>`），返回 `>` 之后的下标 */
function skipTypeArgs(src, i) {
  // src[i] === '<'
  let depth = 0
  while (i < src.length) {
    const c = src[i]
    if (c === "'" || c === '"' || c === '`') {
      i = skipLiteral(src, i)
      continue
    }
    if (c === '<') depth += 1
    else if (c === '>') {
      if (src[i - 1] === '=') {
        // 箭头函数 `=>`：不是泛型闭合
        i += 1
        continue
      }
      depth -= 1
      if (depth === 0) return i + 1
    }
    i += 1
  }
  return src.length
}

/**
 * 扫描 src 中所有 http.<method>( 调用，返回 { line, method, arg }。
 * arg.kind: 'literal'（路径字面量，含模板字符串）| 'dynamic'（变量/调用等，跳过校验）
 */
function findHttpCalls(src) {
  const calls = []
  const lineOf = (idx) => src.slice(0, idx).split('\n').length
  let i = 0
  while (i < src.length) {
    const c = src[i]
    if (c === '/' && (src[i + 1] === '/' || src[i + 1] === '*')) {
      i = skipTrivia(src, i)
      continue
    }
    if (c === "'" || c === '"' || c === '`') {
      i = skipLiteral(src, i)
      continue
    }
    if (!IDENT_START.test(c)) {
      i += 1
      continue
    }
    let j = i
    while (j < src.length && IDENT_PART.test(src[j])) j += 1
    const word = src.slice(i, j)
    if (word !== 'http') {
      i = j
      continue
    }
    const startLine = lineOf(i)
    // http . method <T>? (
    let k = skipTrivia(src, j)
    if (src[k] !== '.') {
      i = j
      continue
    }
    k = skipTrivia(src, k + 1)
    let m = k
    while (m < src.length && IDENT_PART.test(src[m])) m += 1
    const method = src.slice(k, m)
    if (!API_METHODS.has(method)) {
      i = m
      continue
    }
    let p = skipTrivia(src, m)
    if (src[p] === '<') p = skipTrivia(src, skipTypeArgs(src, p))
    if (src[p] !== '(') {
      i = m
      continue
    }
    p = skipTrivia(src, p + 1)
    const q = src[p]
    if (q === "'" || q === '"' || q === '`') {
      const end = skipLiteral(src, p)
      calls.push({ line: startLine, method, kind: 'literal', arg: src.slice(p + 1, end - 1), quote: q })
    } else {
      calls.push({ line: startLine, method, kind: 'dynamic', arg: '' })
    }
    i = m
  }
  return calls
}

const apiUrl = new URL('../src/api/index.ts', import.meta.url)
const apiTs = readFileSync(apiUrl, 'utf8')
const calls = findHttpCalls(apiTs)

if (calls.length === 0) {
  errors.push(`${rel(apiUrl)}: 未找到任何 http.<method>() 调用，脚本可能已与代码脱节，请检查。`)
}

let checked = 0
let skipped = 0
for (const call of calls) {
  if (call.kind === 'dynamic') {
    skipped += 1
    continue
  }
  checked += 1
  if (!call.arg.startsWith('/api/')) {
    errors.push(
      `${rel(apiUrl)}:${call.line} http.${call.method}() 的路径 ${call.quote}${call.arg}${call.quote} ` +
        "未以 '/api/' 开头：baseURL 只含部署前缀，路径必须自带 /api/，否则请求 404。",
    )
  }
}

if (errors.length > 0) {
  console.error(`[check-api-paths] 发现 ${errors.length} 处问题：`)
  for (const e of errors) console.error(`  - ${e}`)
  process.exit(1)
}

console.log(
  `[check-api-paths] OK：apiBase() 仅返回部署前缀；` +
    `api/index.ts 的 ${checked} 条请求路径均以 /api/ 开头` +
    (skipped > 0 ? `（另有 ${skipped} 条动态路径已跳过）` : ''),
)
