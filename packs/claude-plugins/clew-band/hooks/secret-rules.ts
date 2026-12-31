// 생성물이다. `cargo xtask gen-policy-ts`로 다시 만든다.
// secret-guard 규칙: 비밀 파일(.env, .credentials.json, 개인 키, 백업)을 읽는 경로와 명령을 찾는다. 읽기만 막는다.
// 입출력이 없는 순수 함수다. 정본: crates/clew-contracts/data/policy/secrets.json.

const SECRET_NAME = /^(?:\.env|\.credentials\.json|\.claude\.json|\.npmrc|\.netrc|\.git-credentials|id_rsa|id_dsa|id_ecdsa|id_ed25519|mcp_config\.json|oauth_creds\.json|google_accounts\.json|\.notion-token|\.env\..*|(?!(?:process\.env|import\.meta\.env|deno\.env|bun\.env)$)(?:[^.].*\.env|.+\.pem|.+\.key|.+\.p12|.+\.pfx))$/i
const BACKUP_NAME = /(?:\.bak)/i
const SAFE_SUFFIX = /(?:\.example|\.sample|\.template|\.dist|\.pub)$/i
const SECRET_TAIL: readonly (readonly string[])[] = [['.aws', 'credentials'], ['network', 'cookies']]
const SECRET_INSIDE: readonly (readonly string[])[] = [['.clew', 'backup']]
const IN_DIR: readonly { name: string; bare: boolean; exact: readonly string[]; contains: readonly string[] }[] = [
  { name: 'auth.json', bare: true, exact: ['.pi'], contains: ['codex', 'composer', 'opencode'] },
]
// 파일 내용을 출력하는 명령. 이 명령이 있을 때만 셸 명령을 막는다
const READ_VERB = /(^|[\s;|&(])(cat|type|slice|head|tail|less|more|bat|gc|get-content|base64|xxd|od|strings|grep|rg|select-string)(\.exe)?(?=[\s]|$)/i
// 보통 낱말로도 쓰이는 명령(gh pr, cargo fmt). 명령 조각의 첫 낱말일 때만 그 조각을 본다
const FIRST_READ_VERB = /^\s*(?:[A-Za-z_]\w*=\S*\s+)*(?:rev|zcat|tac|certutil|base32|basenc|hexdump|format-hex|paste|cut|sort|nl|wc|fold|shuf|column|pr|expand|unexpand|fmt|comm|join|iconv|egrep|fgrep|sls|diff3)(?:\.exe)?(?=\s|$)/i
const SEARCH_VERB = /^(?:grep|egrep|fgrep|rg|select-string|sls)(?:\.exe)?$/i

function cleanPart(part: string): string {
  const name = part.split(':')[0]
  let end = name.length
  while (end > 0 && (name[end - 1] === '.' || name[end - 1] === ' ')) end--
  return name.slice(0, end)
}

// `.aws/x/../credentials`처럼 돌아가는 경로도 같은 자리로 본다
function pathSegments(path: string): string[] {
  const out: string[] = []
  for (const part of path.split(/[\\/]/).filter(p => p !== '')) {
    if (part === '..') {
      if (out.length > 1 || !/^[A-Za-z]:$/.test(out[0] ?? '')) out.pop()
      continue
    }
    const cleaned = out.length === 0 && /^[A-Za-z]:$/.test(part) ? part : cleanPart(part)
    if (cleaned !== '') out.push(cleaned)
  }
  return out
}

function matchesSecretPathSegments(parts: string[]): boolean {
  const n = parts.length
  for (const tail of SECRET_TAIL) {
    if (n >= tail.length && tail.every((seg, i) => parts[n - tail.length + i].toLowerCase() === seg)) {
      return true
    }
  }
  for (const inside of SECRET_INSIDE) {
    for (let i = 0; i + inside.length < n; i++) {
      if (inside.every((seg, j) => parts[i + j].toLowerCase() === seg)) {
        return true
      }
    }
  }
  return false
}

export function secretPath(given: string): string | null {
  // `C:.env`는 그 드라이브의 현재 폴더에 있는 `.env`다
  const path = given.replace(/^[A-Za-z]:(?![\\/]|$)/, '')
  const raw = path.split(/[\\/]/).pop() ?? ''
  const name = cleanPart(raw)
  if (name === '' || SAFE_SUFFIX.test(name)) return null
  if (SECRET_NAME.test(name) || BACKUP_NAME.test(name)) return name
  const segments = pathSegments(path)
  const lowName = name.toLowerCase()
  const rooted = /^[\\/]/.test(path) || /^[A-Za-z]:[\\/]/.test(path)
  const dirs = segments
    .slice(0, -1)
    .filter((p, idx) => !(idx === 0 && /^[A-Za-z]:$/.test(p)))
    .map(p => p.toLowerCase())
  for (const rule of IN_DIR) {
    if (lowName !== rule.name) continue
    if (rule.bare && !rooted && (dirs.length === 0 || (dirs.length === 1 && dirs[0] === '~'))) return name
    if (dirs.some(d => rule.exact.includes(d) || rule.contains.some(sub => d.includes(sub)))) return name
  }
  return matchesSecretPathSegments(segments) ? name : null
}

export function secretInCommand(command: string): string | null {
  if (READ_VERB.test(command)) return secretInWords(command)
  for (const part of command.split(/[;|&()\r\n]+/)) {
    const hit = FIRST_READ_VERB.test(part) ? secretInWords(part) : null
    if (hit !== null) return hit
  }
  return null
}

function secretInWords(text: string): string | null {
  let patternNext = false
  for (const token of text.split(/[\s;|&()<>]+/)) {
    let word = token.replace(/^['"]|['"]$/g, '')
    // 검색 명령의 첫 인자는 파일이 아니라 찾을 글이다 (grep -r "c.env" src)
    const isPattern = patternNext && word !== '' && !word.startsWith('-')
    if (SEARCH_VERB.test(word)) patternNext = true
    else if (isPattern) patternNext = false
    const colonOpt = /^-(?<name>[A-Za-z]+):(?<val>.*)$/.exec(word)
    if (colonOpt?.groups) {
      const low = colonOpt.groups.name.toLowerCase()
      if (low === 'pattern' || (low.length >= 4 && 'pattern'.startsWith(low))) continue
      word = colonOpt.groups.val.replace(/^['"]|['"]$/g, '')
    }
    // 백슬래시 1개로 시작하면 검색 패턴의 정규식(\.env)이다. 경로는 C:\, .\, \\server(UNC)로 시작한다
    if (/^\\(?!\\)/.test(word)) continue
    const hit = secretPath(word)
    if (hit === null) continue
    // 찾을 글 · 옵션(--exclude=.env) · 제외(!a.env) · 대입(F=.env)은 `*.env` 꼴이어도 파일로 보지 않는다
    if ((isPattern || /^[-!]|=/.test(hit)) && /^[^.].*\.env$/i.test(hit)) continue
    return hit
  }
  return null
}
