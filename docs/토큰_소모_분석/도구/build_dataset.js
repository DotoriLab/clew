// 토큰 누수 조사용 요약 데이터셋을 만든다 (읽기 전용 입력, 쓰기는 ../데이터 한 곳).
// 실행: node build_dataset.js
// 비용 대용값(proxy): 모델 단계마다 그때까지 기록 전체를 다시 읽는다고 보고 (누적 글자 수 / 4)를 더한다. 분류 사이 비교용이다.
const fs = require('fs'), p = require('path'), os = require('os'), cp = require('child_process')
const DAYS = 7
const cut = Date.now() - DAYS * 864e5
const out = p.join(__dirname, '..', '데이터')
fs.mkdirSync(out, { recursive: true })

// ---- Antigravity 세션 ----
const roots = [['cli', p.join(os.homedir(), '.gemini')], ['orca', p.join(process.env.APPDATA, 'orca', 'agy-sessions')]]
const files = []
const walk = (where, d, depth = 0) => {
  if (depth > 7) return
  let es
  try { es = fs.readdirSync(d, { withFileTypes: true }) } catch { return }
  for (const e of es) {
    const f = p.join(d, e.name)
    if (e.isDirectory()) { if (e.name !== 'node_modules') walk(where, f, depth + 1) } else if (e.name === 'transcript.jsonl') files.push([where, f])
  }
}
roots.forEach(([w, r]) => walk(w, r))
const clean = s => String(s || '').replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').trim()
const redact = s => s.replace(/[\w.+-]+@[\w-]+\.[\w.]+/g, '<email>').replace(/\b(?:sk|ghp|gho|AIza)[\w-]{16,}/g, '<token>')
const seen = new Set(), sessions = []
for (const [where, f] of files) {
  const st = fs.statSync(f)
  if (st.mtimeMs < cut) continue
  const id = f.split(p.sep).slice(-4)[0]
  if (seen.has(id + ':' + st.size)) continue
  seen.add(id + ':' + st.size)
  let cum = 0, proxy = 0, steps = 0, users = 0, first = '', t0 = '', t1 = ''
  const hourly = {}
  for (const line of fs.readFileSync(f, 'utf8').split('\n')) {
    if (!line) continue
    let e
    try { e = JSON.parse(line) } catch { continue }
    if (e.type === 'USER_INPUT') { users++; if (!first) first = clean(e.content) }
    if (e.source === 'MODEL') {
      proxy += cum / 4; steps++
      if (e.created_at) { const h = new Date(new Date(e.created_at).getTime() + 9 * 36e5).toISOString().slice(0, 13); hourly[h] = (hourly[h] || 0) + 1 }
    }
    cum += line.length
    if (e.created_at) { t0 ||= e.created_at; t1 = e.created_at }
  }
  sessions.push({
    id: id.slice(0, 8), where, steps, userInputs: users, proxyM: +(proxy / 1e6).toFixed(2), kb: Math.round(cum / 1024),
    start: t0, end: t1,
    coordinator: (/coordinator's Orca session ID is:\s*(\S+)/.exec(first) || [])[1] || null,
    taskId: (/task ID is:\s*(\S+)/.exec(first) || [])[1] || null,
    firstHead: redact(first.slice(0, 300)), firstTail: redact(first.slice(-600)),
    hourlyKstSteps: hourly,
  })
}
sessions.sort((a, b) => b.proxyM - a.proxyM)
fs.writeFileSync(p.join(out, 'agy_sessions.json'), JSON.stringify({ days: DAYS, note: 'proxyM = 누적 글자 수/4의 합 (백만). 토큰 수가 아니라 비교용', sessions }, null, 1))

// ---- 자동 실행 · 봇 (지시문 본문은 뺀다) ----
const run = args => { try { return JSON.parse(cp.execFileSync('orca', args, { encoding: 'utf8', timeout: 30000 })) } catch { return null } }
const autos = run(['automations', 'list', '--json'])
const list = (autos?.result?.automations || autos?.automations || []).map(a => ({
  name: a.name, agent: a.agentId, model: a.bot?.agentSetup?.launch?.model || null, effort: a.bot?.agentSetup?.launch?.options?.effort || null,
  rrule: a.rrule, reuseSession: a.reuseSession, missedRunPolicy: a.missedRunPolicy, enabled: a.enabled, lastRunAt: a.lastRunAt,
}))
fs.writeFileSync(p.join(out, 'automations.json'), JSON.stringify(list, null, 1))

// ---- Claude 사용량 요약 (프로젝트 x 모델 x 날) ----
const usage = JSON.parse(fs.readFileSync(p.join(process.env.APPDATA, 'orca', 'orca-claude-usage.json'), 'utf8'))
const days = usage.dailyAggregates.filter(d => d.day >= new Date(cut).toISOString().slice(0, 10))
fs.writeFileSync(p.join(out, 'claude_usage_by_project.json'), JSON.stringify(days.map(d => ({
  day: d.day, model: d.model, project: String(d.projectLabel || d.projectKey).replace(/\\/g, '/').split('/').slice(-2).join('/'),
  turns: d.turnCount, cacheRead: d.cacheReadTokens, cacheWrite: d.cacheWriteTokens, cacheWrite1h: d.cacheWrite1hTokens, output: d.outputTokens,
})), null, 0))
const longSessions = usage.sessions.filter(s => s.lastTimestamp >= new Date(cut).toISOString() && s.turnCount >= 100).map(s => ({
  id: s.sessionId.slice(0, 8), model: s.model, turns: s.turnCount, cacheRead: s.totalCacheReadTokens, cacheWrite: s.totalCacheWriteTokens,
  first: s.firstTimestamp, last: s.lastTimestamp, cwd: String(s.lastCwd || '').replace(/\\/g, '/').split('/').slice(-2).join('/'),
}))
fs.writeFileSync(p.join(out, 'claude_long_sessions.json'), JSON.stringify(longSessions, null, 1))
console.log('agy sessions', sessions.length, '| automations', list.length, '| claude day rows', days.length, '| claude long sessions', longSessions.length)
