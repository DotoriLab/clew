import { expect, test } from 'claude-code/testing'

import { secretInCommand, secretPath } from './secret-rules'

test('비밀 파일 경로를 알아본다', () => {
  expect(secretPath('C:\\proj\\.env')).toBe('.env')
  expect(secretPath('/proj/.env.local')).toBe('.env.local')
  expect(secretPath('/home/me/.claude/.credentials.json')).toBe('.credentials.json')
  expect(secretPath('/home/me/.ssh/id_ed25519')).toBe('id_ed25519')
  expect(secretPath('/proj/server.pem')).toBe('server.pem')
  expect(secretPath('C:\\proj\\.env.')).toBe('.env')
  expect(secretPath('C:\\proj\\.env ')).toBe('.env')
  expect(secretPath('C:\\proj\\.env::$DATA')).toBe('.env')
  expect(secretPath('C:\\proj\\server.pem::$DATA')).toBe('server.pem')
  expect(secretPath('C:\\.env')).toBe('.env')
  expect(secretPath('C:\\proj\\mcp_config.json')).toBe('mcp_config.json')
  expect(secretPath('/home/me/oauth_creds.json')).toBe('oauth_creds.json')
  expect(secretPath('/home/me/google_accounts.json')).toBe('google_accounts.json')
  expect(secretPath('/home/me/.git-credentials')).toBe('.git-credentials')
  expect(secretPath('C:\\Users\\me\\.aws\\credentials')).toBe('credentials')
  expect(secretPath('/home/me/.aws/credentials')).toBe('credentials')
  expect(secretPath('/proj/notes.bak')).toBe('notes.bak')
  expect(secretPath('/proj/db.bak.1')).toBe('db.bak.1')
  expect(secretPath('/home/me/.clew/backup/packs/a')).toBe('a')
  expect(secretPath('C:\\Users\\me\\.clew\\backup\\files\\SKILL.md')).toBe('SKILL.md')
})

test('예시·일반 파일은 막지 않는다', () => {
  expect(secretPath('/home/me/.clew/backup')).toBe(null)
  expect(secretPath('/proj/credentials')).toBe(null)
  expect(secretPath('C:\\')).toBe(null)
  expect(secretPath('C:')).toBe(null)
  expect(secretPath('/proj/.env.example')).toBe(null)
  expect(secretPath('/proj/.env.sample')).toBe(null)
  expect(secretPath('/proj/id_ed25519.pub')).toBe(null)
  expect(secretPath('/proj/environment.ts')).toBe(null)
  expect(secretPath('')).toBe(null)
})

test('정본 정책에서 새로 더해진 비밀 이름과 폴더 조건을 판정한다', () => {
  expect(secretPath('/home/me/.claude.json')).toBe('.claude.json')
  expect(secretPath('/proj/.npmrc')).toBe('.npmrc')
  expect(secretPath('/home/me/.netrc')).toBe('.netrc')
  expect(secretPath('/proj/prod.env')).toBe('prod.env')
  expect(secretPath('auth.json')).toBe('auth.json')
  expect(secretPath('./auth.json')).toBe('auth.json')
  expect(secretPath('~/auth.json')).toBe('auth.json')
  expect(secretPath('/home/me/.pi/auth.json')).toBe('auth.json')
  expect(secretPath('C:\\Users\\me\\.codex\\auth.json')).toBe('auth.json')
  expect(secretPath('/home/me/.config/opencode/auth.json')).toBe('auth.json')
  expect(secretPath('/home/me/.config/composer/auth.json')).toBe('auth.json')
  expect(secretPath('/proj/locales/en/auth.json')).toBe(null)
  expect(secretPath('process.env')).toBe(null)
  expect(secretPath('import.meta.env')).toBe(null)
  expect(secretPath('.scripts.env')).toBe(null)
  expect(secretInCommand('cat .npmrc')).toBe('.npmrc')
  expect(secretInCommand('cat prod.env')).toBe('prod.env')
  expect(secretInCommand('grep process.env src/app.ts')).toBe(null)
})

test('셸 명령에서 비밀 파일 읽기를 찾는다', () => {
  expect(secretInCommand('cat .env')).toBe('.env')
  expect(secretInCommand('Get-Content C:\\home\\me\\.claude\\.credentials.json')).toBe('.credentials.json')
  expect(secretInCommand('type "secrets\\.env.production"')).toBe('.env.production')
  expect(secretInCommand('cat .env.example')).toBe(null)
  expect(secretInCommand('slice .env:1-10')).toBe('.env')
  expect(secretInCommand('ls -la')).toBe(null)
  // 정규식 검색 패턴(\.env)은 경로가 아니다
  expect(secretInCommand('grep "\\.env" README.md')).toBe(null)
  expect(secretInCommand('Get-Content -Path:.env')).toBe('.env')
  expect(secretInCommand('Get-Content -Path:.env::$DATA')).toBe('.env')
  expect(secretInCommand('Get-Content -LiteralPath:C:\\a\\b\\.env')).toBe('.env')
  expect(secretInCommand('Select-String -Pattern KEY -Path:mcp_config.json')).toBe('mcp_config.json')
  expect(secretInCommand('Select-String -Pattern:.env -Path:README.md')).toBe(null)
  expect(secretInCommand('Select-String -Patt:.env -Path:README.md')).toBe(null)
  expect(secretInCommand('Get-Content -Path:README.md -Encoding:utf8')).toBe(null)
})

test('보통 낱말로도 쓰이는 읽기 명령은 조각의 첫 낱말일 때만 막는다', () => {
  expect(secretInCommand('sort .env')).toBe('.env')
  expect(secretInCommand('git status; LC_ALL=C sort .env')).toBe('.env')
  expect(secretInCommand('echo a | paste - .env')).toBe('.env')
  expect(secretInCommand('gh pr create --body "document the .env setup"')).toBe(null)
  expect(secretInCommand('cargo fmt && git add certs/dev.pem')).toBe(null)
  expect(secretInCommand('git status | wc -l; git add certs/dev.pem')).toBe(null)
})

test('찾을 글 · 옵션 · 대입은 `*.env` 꼴이어도 막지 않고, 그 뒤의 파일은 막는다', () => {
  expect(secretInCommand('grep -r --exclude=.env KEY src')).toBe(null)
  expect(secretInCommand('grep -r "c.env" src')).toBe(null)
  expect(secretInCommand('rg -n config.env docs; cat README.md')).toBe(null)
  expect(secretInCommand("rg KEY -g '!.env' -g '!*.env' src")).toBe(null)
  expect(secretInCommand('F=.env; F=a.txt; cat $F')).toBe(null)
  expect(secretInCommand('grep KEY prod.env')).toBe('prod.env')
  expect(secretInCommand('grep -r --exclude=.env KEY prod.env')).toBe('prod.env')
  expect(secretInCommand('grep .env README.md')).toBe('.env')
  expect(secretInCommand('cat C:.env')).toBe('.env')
})

test('점이 길게 이어진 이름도 바로 판정한다', () => {
  const started = Date.now()
  expect(secretPath('.'.repeat(200_000) + 'x')).toBe(null)
  expect(Date.now() - started).toBeLessThan(1000)
})

test('돌아가는 경로(..)도 같은 자리로 본다', () => {
  expect(secretPath('/home/me/.aws/x/../credentials')).toBe('credentials')
  expect(secretPath('C:\\..\\Users\\me\\.aws\\credentials')).toBe('credentials')
  expect(secretPath('/home/me/.aws/../credentials')).toBe(null)
  expect(secretInCommand('cat .aws/x/../credentials')).toBe('credentials')
})

test('clew-sh MCP 의 명령도 Bash 처럼 비밀 파일 읽기를 거부한다', async ($, on) => {
  on('tool.call', () => ({ result: {} }) as any)
  for (const input of [
    { tool: 'mcp__clew-sh__run', cmd: 'cat .env' },
    { tool: 'mcp__clew-sh__run_batch', cmds: ['ls', 'cat .env'] },
    { tool: 'mcp__clew-sh__run_batch', jobs: [{ id: 'a', cmd: 'cat .env' }] },
    { tool: 'mcp__clew-sh__session', action: 'write', id: 's1', input: 'cat .env\n' },
  ]) {
    expect(JSON.stringify(await ($.tool as any).call(input))).toContain('secret-guard 막음')
  }
  const ok = await ($.tool as any).call({ tool: 'mcp__clew-sh__run', cmd: 'ls' })
  expect(JSON.stringify(ok)).not.toContain('secret-guard')
})

test('Grep 으로 비밀 파일을 지정하면 거부되고 예시·폴더는 지나간다', async ($, on) => {
  on('tool.call', () => ({ result: {} }) as any)
  const denied: any = await ($.tool as any).call({ tool: 'Grep', path: 'C:\\proj\\.env', pattern: 'SECRET' })
  expect(JSON.stringify(denied)).toContain('secret-guard 막음')
  const example: any = await ($.tool as any).call({ tool: 'Grep', path: 'C:\\proj\\.env.example', pattern: 'SECRET' })
  expect(JSON.stringify(example)).not.toContain('secret-guard')
  const folder: any = await ($.tool as any).call({ tool: 'Grep', path: 'C:\\proj\\src', pattern: 'SECRET' })
  expect(JSON.stringify(folder)).not.toContain('secret-guard')
})
