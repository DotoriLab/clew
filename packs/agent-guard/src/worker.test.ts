// clew-band 의 가드 시험과 같은 사례다. 훅 시험은 Orca 가 하는 대로 이 워커만 체인에 두고 돌린다.
import { assert, mockHost, mountWorker, test } from 'orca/testing'
import { corruptReason } from './edit-rules'
import { secretInCommand, secretPath } from './secret-rules'
import * as main from './worker'

const before = (tool: string, input: Record<string, unknown>) => ({ agent: 'claude', workspaceId: null, tool, input })

test('따옴표 안과 heredoc 본문의 글자에는 걸리지 않는다', () => {
  assert.equal(corruptReason('git commit -m "docs: sed -i 사용법 설명"', 'Bash'), null)
  assert.equal(corruptReason('python3 -c "import sys; sys.stdout.write(open(a).read())"', 'Bash'), null)
  assert.equal(corruptReason('psql <<EOF > /dev/null\nselect 1;\nEOF', 'Bash'), null)
  assert.equal(corruptReason('perl -Mstrict -Mwarnings -e "print 1"', 'Bash'), null)
  assert.equal(corruptReason('make | tee log; psql <<EOF\nselect 1;\nEOF', 'Bash'), null)
})

test('파일을 깨뜨리는 명령을 잡는다', () => {
  assert.equal(corruptReason("sed -i 's/a/b/' src/x.ts", 'Bash'), 'sed -i')
  assert.equal(corruptReason("sed -ie 's/a/b/' x", 'Bash'), 'sed -i')
  assert.equal(corruptReason('bash -c "sed -i s/a/b/ x"', 'Bash'), 'sed -i')
  assert.equal(corruptReason('perl -pi -e "s/a/b/" x', 'Bash'), 'perl -i')
  assert.equal(corruptReason("cat > a.txt <<'EOF'\nhi\nEOF", 'Bash'), 'heredoc 으로 파일 쓰기')
  assert.equal(corruptReason('tee a.txt <<EOF\nhi\nEOF', 'Bash'), 'heredoc 으로 파일 쓰기')
  assert.equal(
    corruptReason("python -c \"p=open('a').read().replace('x','y'); open('a','w').write(p)\"", 'PowerShell'),
    'python 문자열 치환 후 덮어쓰기'
  )
  assert.equal(corruptReason("(Get-Content a) -creplace 'a','b' | Set-Content a", 'PowerShell'), 'PowerShell 문자열 치환 후 덮어쓰기')
})

test('비밀 파일 경로와 읽기 명령을 알아본다', () => {
  assert.equal(secretPath('C:\\proj\\.env'), '.env')
  assert.equal(secretPath('/proj/.env.local'), '.env.local')
  assert.equal(secretPath('C:\\Users\\me\\.claude\\.credentials.json'), '.credentials.json')
  assert.equal(secretPath('/home/me/.ssh/id_ed25519'), 'id_ed25519')
  assert.equal(secretPath('/proj/server.pem'), 'server.pem')
  assert.equal(secretPath('C:\\proj\\.env.'), '.env')
  assert.equal(secretPath('C:\\proj\\.env '), '.env')
  assert.equal(secretPath('C:\\proj\\.env::$DATA'), '.env')
  assert.equal(secretPath('C:\\proj\\server.pem::$DATA'), 'server.pem')
  assert.equal(secretPath('C:\\.env'), '.env')
  assert.equal(secretPath('C:\\proj\\mcp_config.json'), 'mcp_config.json')
  assert.equal(secretPath('/home/me/oauth_creds.json'), 'oauth_creds.json')
  assert.equal(secretPath('/home/me/google_accounts.json'), 'google_accounts.json')
  assert.equal(secretPath('/home/me/.git-credentials'), '.git-credentials')
  assert.equal(secretPath('C:\\Users\\me\\.aws\\credentials'), 'credentials')
  assert.equal(secretPath('/home/me/.aws/credentials'), 'credentials')
  assert.equal(secretPath('/proj/notes.bak'), 'notes.bak')
  assert.equal(secretPath('/proj/db.bak.1'), 'db.bak.1')
  assert.equal(secretPath('/home/me/.clew/backup/packs/a'), 'a')
  assert.equal(secretPath('C:\\Users\\me\\.clew\\backup\\files\\SKILL.md'), 'SKILL.md')
  assert.equal(secretPath('/home/me/.clew/backup'), null)
  assert.equal(secretPath('/proj/credentials'), null)
  assert.equal(secretPath('C:\\'), null)
  assert.equal(secretPath('C:'), null)
  assert.equal(secretPath('/proj/.env.example'), null)
  assert.equal(secretPath('/proj/id_ed25519.pub'), null)
  assert.equal(secretPath('/proj/environment.ts'), null)
  assert.equal(secretPath(''), null)
  assert.equal(secretInCommand('cat .env'), '.env')
  assert.equal(secretInCommand('Get-Content C:\\Users\\me\\.claude\\.credentials.json'), '.credentials.json')
  assert.equal(secretInCommand('cat .env.example'), null)
  assert.equal(secretInCommand('slice .env:1-10'), '.env')
  assert.equal(secretInCommand('git status'), null)
})

test('정본 정책에서 새로 더해진 비밀 이름과 폴더 조건을 판정한다', () => {
  assert.equal(secretPath('/home/me/.claude.json'), '.claude.json')
  assert.equal(secretPath('/proj/.npmrc'), '.npmrc')
  assert.equal(secretPath('/home/me/.netrc'), '.netrc')
  assert.equal(secretPath('/proj/prod.env'), 'prod.env')
  assert.equal(secretPath('auth.json'), 'auth.json')
  assert.equal(secretPath('./auth.json'), 'auth.json')
  assert.equal(secretPath('~/auth.json'), 'auth.json')
  assert.equal(secretPath('/home/me/.pi/auth.json'), 'auth.json')
  assert.equal(secretPath('C:\\Users\\me\\.codex\\auth.json'), 'auth.json')
  assert.equal(secretPath('/home/me/.config/opencode/auth.json'), 'auth.json')
  assert.equal(secretPath('/home/me/.config/composer/auth.json'), 'auth.json')
  assert.equal(secretPath('/proj/locales/en/auth.json'), null)
  assert.equal(secretPath('process.env'), null)
  assert.equal(secretPath('import.meta.env'), null)
  assert.equal(secretPath('.scripts.env'), null)
  assert.equal(secretInCommand('cat .npmrc'), '.npmrc')
  assert.equal(secretInCommand('cat prod.env'), 'prod.env')
  assert.equal(secretInCommand('grep process.env src/app.ts'), null)
})

test('보통 낱말로도 쓰이는 읽기 명령은 조각의 첫 낱말일 때만 막고, 돌아가는 경로도 본다', () => {
  assert.equal(secretInCommand('sort .env'), '.env')
  assert.equal(secretInCommand('git status; LC_ALL=C sort .env'), '.env')
  assert.equal(secretInCommand('echo a | paste - .env'), '.env')
  assert.equal(secretInCommand('gh pr create --body "document the .env setup"'), null)
  assert.equal(secretInCommand('cargo fmt && git add certs/dev.pem'), null)
  assert.equal(secretInCommand('git status | wc -l; git add certs/dev.pem'), null)
  assert.equal(secretPath('/home/me/.aws/x/../credentials'), 'credentials')
  assert.equal(secretPath('/home/me/.aws/../credentials'), null)
})

test('찾을 글 · 옵션 · 대입은 `*.env` 꼴이어도 막지 않고, 그 뒤의 파일은 막는다', () => {
  assert.equal(secretInCommand('grep -r --exclude=.env KEY src'), null)
  assert.equal(secretInCommand('grep -r "c.env" src'), null)
  assert.equal(secretInCommand('rg -n config.env docs; cat README.md'), null)
  assert.equal(secretInCommand("rg KEY -g '!.env' -g '!*.env' src"), null)
  assert.equal(secretInCommand('F=.env; F=a.txt; cat $F'), null)
  assert.equal(secretInCommand('grep KEY prod.env'), 'prod.env')
  assert.equal(secretInCommand('grep -r --exclude=.env KEY prod.env'), 'prod.env')
  assert.equal(secretInCommand('grep .env README.md'), '.env')
  assert.equal(secretInCommand('cat C:.env'), '.env')
})

test('점이 길게 이어진 이름도 바로 판정한다', () => {
  const started = Date.now()
  assert.equal(secretPath('.'.repeat(200_000) + 'x'), null)
  assert.ok(Date.now() - started < 1000)
})

test('검색 패턴 속 정규식 글자는 파일로 보지 않고, 경로는 막는다', () => {
  assert.equal(secretInCommand(`git ls-files | Select-String -Pattern '\\.credentials|(^|/)\\.env'`), null)
  assert.equal(secretInCommand('grep -E "\\.env$" list.txt'), null)
  assert.equal(secretInCommand('Get-Content C:\\proj\\.env'), '.env')
  assert.equal(secretInCommand('Get-Content -Path:.env'), '.env')
  assert.equal(secretInCommand('Get-Content -Path:.env::$DATA'), '.env')
  assert.equal(secretInCommand('Get-Content -LiteralPath:C:\\a\\b\\.env'), '.env')
  assert.equal(secretInCommand('Select-String -Pattern KEY -Path:mcp_config.json'), 'mcp_config.json')
  assert.equal(secretInCommand('Select-String -Pattern:.env -Path:README.md'), null)
  assert.equal(secretInCommand('Select-String -Patt:.env -Path:README.md'), null)
  assert.equal(secretInCommand('Get-Content -Path:README.md -Encoding:utf8'), null)
  assert.equal(secretInCommand('cat .\\.env'), '.env')
  assert.equal(secretInCommand('type \\\\server\\share\\.env'), '.env')
})

test('훅: 깨뜨리는 명령과 비밀 파일 읽기는 한국어 사유로 거부하고, 나머지는 그대로 통과한다', async () => {
  const worker = await mountWorker(main)

  for (const [tool, input] of [
    ['Bash', { command: "sed -i 's/a/b/' src/x.ts" }],
    ['PowerShell', { command: "(Get-Content a.txt) -replace 'a','b' | Set-Content a.txt" }],
  ] as const) {
    const d = await worker.hooks.fire('agent.tool.before', before(tool, input))
    assert.equal(d.kind, 'deny')
    if (d.kind === 'deny') assert.match(d.reason, /^✗ edit-guard 막음 · .*\n이유 .*\n대신 .*\n재시도 /)
  }

  for (const [tool, input] of [
    ['Read', { file_path: 'C:\\proj\\.env' }],
    ['Grep', { path: 'C:\\proj\\.env', pattern: 'KEY' }],
    ['Bash', { command: 'cat .env' }],
  ] as const) {
    const d = await worker.hooks.fire('agent.tool.before', before(tool, input))
    assert.equal(d.kind, 'deny')
    if (d.kind === 'deny') assert.match(d.reason, /^✗ secret-guard 막음 · /)
  }

  // 위험 명령 확인은 앱 권한 규칙(permissions.ask)이 맡는다. 이 가드는 묻지 않는다.
  for (const [tool, input] of [
    ['Bash', { command: 'ls -la' }],
    ['Bash', { command: 'rm -rf build' }],
    ['Read', { file_path: 'C:\\proj\\.env.example' }],
    ['Grep', { path: 'C:\\proj\\.env.example', pattern: 'KEY' }],
    ['Grep', { path: 'C:\\proj\\src', pattern: 'KEY' }],
    ['Edit', { file_path: 'a.ts' }],
    ['Bash', {}],
  ] as const) {
    const d = await worker.hooks.fire('agent.tool.before', before(tool, input))
    assert.equal(d.kind, 'continue')
  }

  // 로그에는 명령 내용이 없다
  assert.ok(worker.logs.every((line) => !line.includes('.env') && !line.includes('sed -i')))
  await worker.deactivate()
})

test('훅: clew-sh MCP 의 명령도 같은 규칙으로 거부한다', async () => {
  const worker = await mountWorker(main)
  for (const [tool, input] of [
    ['mcp__clew-sh__run', { cmd: 'cat .env' }],
    ['mcp__clew-sh__run', { cmd: "sed -i 's/a/b/' x" }],
    ['mcp__clew-sh__run_batch', { cmds: ['ls', 'cat .env'] }],
    ['mcp__clew-sh__run_batch', { jobs: [{ id: 'a', cmd: 'cat .env' }] }],
    ['mcp__clew-sh__session', { action: 'write', id: 's1', input: 'cat .env\n' }],
  ] as const) {
    assert.equal((await worker.hooks.fire('agent.tool.before', before(tool, input))).kind, 'deny')
  }
  assert.equal((await worker.hooks.fire('agent.tool.before', before('mcp__clew-sh__run', { cmd: 'ls' }))).kind, 'continue')
  assert.equal((await worker.hooks.fire('agent.tool.before', before('mcp__clew-sh__run_batch', { jobs: [null] }))).kind, 'continue')
  await worker.deactivate()
})

const tick = () => new Promise((resolve) => setTimeout(resolve, 20)) // 시작할 때 읽는 설정이 메모리에 오기를 기다린다

test('설정: 가드마다 끌 수 있고, 다른 가드는 계속 막는다', async () => {
  const sed = before('Bash', { command: "sed -i 's/a/b/' x" })
  const env = before('Read', { file_path: 'C:\\proj\\.env' })

  const editOff = await mountWorker(main, { host: mockHost({ settings: { editGuard: false } }) })
  await tick()
  assert.equal((await editOff.hooks.fire('agent.tool.before', sed)).kind, 'continue')
  assert.equal((await editOff.hooks.fire('agent.tool.before', env)).kind, 'deny')
  await editOff.deactivate()

  const secretOff = await mountWorker(main, { host: mockHost({ settings: { secretGuard: false } }) })
  await tick()
  assert.equal((await secretOff.hooks.fire('agent.tool.before', env)).kind, 'continue')
  assert.equal((await secretOff.hooks.fire('agent.tool.before', before('Grep', { path: 'C:\\proj\\.env' }))).kind, 'continue')
  assert.equal((await secretOff.hooks.fire('agent.tool.before', before('Bash', { command: 'cat .env' }))).kind, 'continue')
  assert.equal((await secretOff.hooks.fire('agent.tool.before', sed)).kind, 'deny')
  await secretOff.deactivate()
})

test('설정을 못 읽으면 가드는 켜진 채로 둔다', async () => {
  const host = mockHost({ results: { 'settings.get': () => { throw new Error('unavailable') } } })
  const worker = await mountWorker(main, { host })
  await tick()
  assert.equal((await worker.hooks.fire('agent.tool.before', before('Bash', { command: "sed -i 's/a/b/' x" }))).kind, 'deny')
  assert.ok(worker.logs.some((line) => line.includes('settings read failed')))
  await worker.deactivate()
})
