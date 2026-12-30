"""토큰 소모 분석 논문형 보고서를 만든다. 수치는 Orca 사용량 파일과 로그 집계(JSON)에서 계산한다.

실행: python build_report.py <scan.json>   (결과: 같은 폴더의 report.html)
"""
import json
import os
import pathlib
import sys

FROM, TO = '2026-12-03', '2026-12-09'
# 입력 토큰 1개를 1로 본 API 요금 배수. 구독 한도의 가중치는 공개돼 있지 않아 대용 지표로만 쓴다.
WEIGHTS = {'cacheRead': 0.1, 'write5m': 1.25, 'write1h': 2.0, 'output': 5.0}
MODELS = [('claude-sonnet-5-5', 'Sonnet 5.5', '#999'), ('claude-opus-5-5', 'Opus 5.5', '#111'),
          ('claude-fable-5-2', 'Fable 5.2', 'url(#hatch)'), ('claude-haiku-5-5', 'Haiku 5.5', '#fff')]
BUCKETS = [(10, '1–9'), (50, '10–49'), (100, '50–99'), (500, '100–499'), (10**9, '500+')]


def total(rows, field):
    return sum(r.get(field) or 0 for r in rows)


def load():
    usage = json.loads((pathlib.Path(os.environ['APPDATA']) / 'orca/orca-claude-usage.json').read_text('utf-8'))
    days = [d for d in usage['dailyAggregates'] if FROM <= d['day'] <= TO]
    sessions = [s for s in usage['sessions'] if s['lastTimestamp'] >= FROM]
    return days, sessions


def weighted(rows):
    write, hour = total(rows, 'cacheWriteTokens'), total(rows, 'cacheWrite1hTokens')
    return {'cacheRead': total(rows, 'cacheReadTokens') * WEIGHTS['cacheRead'],
            'write1h': hour * WEIGHTS['write1h'],
            'write5m': (write - hour) * WEIGHTS['write5m'],
            'output': total(rows, 'outputTokens') * WEIGHTS['output']}


def buckets(sessions):
    result, low = [], 0
    for high, label in BUCKETS:
        rows = [s for s in sessions if low <= s['turnCount'] < high]
        result.append((label, rows))
        low = high
    return result


def share(part, whole):
    return 100 * part / whole if whole else 0.0


# ---------- SVG ----------

def text(x, y, body, size=8, anchor='start', weight=400, fill='#000'):
    return (f'<text x="{x:.1f}" y="{y:.1f}" font-size="{size}" text-anchor="{anchor}" '
            f'font-weight="{weight}" fill="{fill}">{body}</text>')


def rect(x, y, w, h, fill, stroke='#000'):
    return f'<rect x="{x:.1f}" y="{y:.1f}" width="{w:.1f}" height="{h:.1f}" fill="{fill}" stroke="{stroke}" stroke-width="0.6"/>'


def line(x1, y1, x2, y2, stroke='#000', dash='', arrow=False):
    extra = (f' stroke-dasharray="{dash}"' if dash else '') + (' marker-end="url(#arrow)"' if arrow else '')
    return f'<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="{stroke}" stroke-width="0.7"{extra}/>'


def svg(height, parts):
    defs = ('<defs><pattern id="hatch" width="4" height="4" patternTransform="rotate(45)" patternUnits="userSpaceOnUse">'
            '<rect width="4" height="4" fill="#fff"/><line x1="0" y1="0" x2="0" y2="4" stroke="#000" stroke-width="1.4"/></pattern>'
            '<marker id="arrow" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="6" markerHeight="6" orient="auto">'
            '<path d="M0 0L8 4L0 8z"/></marker></defs>')
    return (f'<svg viewBox="0 0 760 {height}" width="100%" xmlns="http://www.w3.org/2000/svg" '
            f'style="display:block;font-family:\'Noto Serif KR\',serif">{defs}{"".join(parts)}</svg>')


def y_axis(x0, x1, base, height, top, step, unit):
    parts = []
    for v in range(0, top + 1, step):
        y = base - height * v / top
        parts += [line(x0, y, x1, y, '#ddd'), text(x0 - 4, y + 3, f'{v}{unit}', 7, 'end')]
    return parts + [line(x0, base, x1, base)]


def fig_daily(days):
    parts = [text(8, 12, '(a) 일별 API 턴 (천 턴)', 8.5, weight=700),
             text(430, 12, '(b) 가중 비용의 구성 (%)', 8.5, weight=700)]
    base, height, top = 170, 130, 14
    parts += y_axis(34, 400, base, height, top, 2, '')
    for i, day in enumerate(sorted({d['day'] for d in days})):
        x, y = 44 + i * 51, base
        for key, _, fill in MODELS:
            h = height * total([d for d in days if d['day'] == day and d['model'] == key], 'turnCount') / (top * 1000)
            y -= h
            parts.append(rect(x, y, 32, h, fill))
        parts.append(text(x + 16, base + 11, day[5:], 7, 'middle'))
        parts.append(text(x + 16, y - 3, f'{total([d for d in days if d["day"] == day], "turnCount") / 1000:.1f}', 7, 'middle'))
    for i, (_, name, fill) in enumerate(MODELS):
        parts += [rect(60 + i * 85, 190, 9, 9, fill), text(73 + i * 85, 198, name, 7.5)]

    cost = weighted(days)
    whole = sum(cost.values())
    names = [('cacheRead', 'Cache Read ×0.1'), ('write1h', 'Cache Write 1h ×2'),
             ('output', 'Output ×5'), ('write5m', 'Cache Write 5m ×1.25')]
    for i, (key, name) in enumerate(names):
        y, pct = 34 + i * 38, share(cost[key], whole)
        parts += [text(430, y, name, 7.8), rect(430, y + 5, 270 * pct / 60, 14, ['#111', '#777', '#bbb', '#fff'][i]),
                  text(436 + 270 * pct / 60, y + 16, f'{pct:.1f}%', 8, weight=700)]
    return svg(206, parts)


def fig_pareto(sessions):
    parts = []
    base, height, top = 165, 140, 60
    parts += y_axis(34, 750, base, height, top, 10, '%')
    series = [('세션 수', None, '#fff'), ('Cache Read', 'totalCacheReadTokens', '#111'),
              ('Cache Write', 'totalCacheWriteTokens', '#999'), ('Output', 'totalOutputTokens', 'url(#hatch)')]
    for i, (label, rows) in enumerate(buckets(sessions)):
        x = 52 + i * 142
        for j, (_, field, fill) in enumerate(series):
            pct = share(len(rows), len(sessions)) if field is None else share(total(rows, field), total(sessions, field))
            h = height * pct / top
            parts += [rect(x + j * 27, base - h, 25, h, fill), text(x + j * 27 + 12.5, base - h - 3, f'{pct:.0f}', 7, 'middle')]
        parts.append(text(x + 53, base + 11, f'{label}턴 (n={len(rows)})', 7.5, 'middle'))
    for i, (name, _, fill) in enumerate(series):
        parts += [rect(220 + i * 95, 186, 9, 9, fill), text(233 + i * 95, 194, name, 7.5)]
    return svg(200, parts)


def fig_harness():
    def box(x, y, w, title, body, dashed=False):
        dash = ' stroke-dasharray="4,2"' if dashed else ''
        out = [f'<rect x="{x}" y="{y}" width="{w}" height="36" fill="#fff" stroke="#000" stroke-width="0.8"{dash}/>',
               text(x + w / 2, y + 15, title, 8.2, 'middle', 700), text(x + w / 2, y + 28, body, 7.2, 'middle')]
        return ''.join(out)

    parts = [box(8, 80, 130, '에이전트 행동', '모델 호출 · 도구 호출'),
             box(215, 14, 215, 'G1 컨텍스트 상한', 'settings.json: autoCompactWindow'),
             box(215, 80, 215, 'G2 모델 관문', 'PreToolUse: Agent · worker-start'),
             box(215, 146, 215, 'G3 대기 관문', 'PreToolUse: Bash · PowerShell'),
             box(525, 14, 225, '요약 후 계속', '기존 인계 훅이 맥락을 다시 읽음'),
             box(525, 80, 225, '거부 + 사유', 'fable 차단, opus는 사유 표기'),
             box(525, 146, 225, '거부 + 대안', 'run_in_background 또는 Monitor'),
             box(8, 146, 130, '문서 규칙', '권고만 가능 (강제 없음)', dashed=True)]
    for y in (32, 98, 164):
        parts += [line(138, 98, 213, y, arrow=True), line(430, y, 523, y, arrow=True)]
    parts.append(line(73, 146, 73, 118, dash='3,2', arrow=True))
    return svg(190, parts)


# ---------- 본문 ----------

def table(number, title, head, rows, span=False):
    numeric_cols = [i for i, c in enumerate(rows[0]) if c[:1].isdigit()]
    cls = lambda i: ' class="num"' if i in numeric_cols else ''
    body = ''.join('<tr>' + ''.join(f'<td{cls(i)}>{c}</td>' for i, c in enumerate(r)) + '</tr>' for r in rows)
    return (f'<div class="{"span-float" if span else "col-float"}"><div class="tbl-cap"><span class="tbl-num">TABLE {number}</span>'
            f'<span class="tbl-title">{title}</span></div><table class="ieee"><thead><tr>'
            + ''.join(f'<th{cls(i)}>{h}</th>' for i, h in enumerate(head)) + f'</tr></thead><tbody>{body}</tbody></table></div>')


def figure(number, drawing, caption):
    return (f'<div class="span-float"><div class="fig-frame">{drawing}</div>'
            f'<div class="fig-cap"><strong>Fig. {number}.</strong> {caption}</div></div>')


def build(days, sessions, scan, template):
    style = template[template.index('<link rel="preconnect"'):template.index('</head>')]
    style = style.replace('TECHNICAL RESEARCH REPORT · VOL. 1, NO. 1', 'AGENT TOKEN CONSUMPTION · TECHNICAL REPORT')
    style = style.replace('SHORT RUNNING TITLE', 'HARNESS-LEVEL CONTROL')
    # 소절 제목은 h3 대신 런인 헤드로 쓴다: h3의 break-after: avoid가 Chrome 인쇄에서 첫 2단 구간 전체를 2쪽으로 밀어냈다 (시험으로 확인)
    style = style.replace('</style>', '.runin{font-weight:700;font-style:italic}</style>')

    turns = total(days, 'turnCount')
    cost = weighted(days)
    whole = sum(cost.values())
    read_pct = share(cost['cacheRead'], whole)
    write_pct = share(cost['write1h'] + cost['write5m'], whole)
    long_rows = buckets(sessions)[-1][1]
    long_n_pct = share(len(long_rows), len(sessions))
    long_read = share(total(long_rows, 'totalCacheReadTokens'), total(sessions, 'totalCacheReadTokens'))
    long_write = share(total(long_rows, 'totalCacheWriteTokens'), total(sessions, 'totalCacheWriteTokens'))
    long_out = share(total(long_rows, 'totalOutputTokens'), total(sessions, 'totalOutputTokens'))
    bots = [d for d in days if 'orca/bots' in (str(d.get('projectKey')) + str(d.get('projectLabel'))).replace('\\', '/').lower()]

    model_rows = []
    for key, name, _ in MODELS:
        rows = [d for d in days if d['model'] == key]
        model_rows.append([name, f'{total(rows, "turnCount"):,}', f'{share(total(rows, "turnCount"), turns):.1f}%',
                           f'{total(rows, "cacheReadTokens") / 1e6:,.0f}', f'{total(rows, "cacheWriteTokens") / 1e6:,.1f}',
                           f'{total(rows, "outputTokens") / 1e6:,.1f}', f'{share(sum(weighted(rows).values()), whole):.1f}%'])
    opus_fable = sum(share(total([d for d in days if d['model'] == m], 'turnCount'), turns)
                     for m in ('claude-opus-5-5', 'claude-fable-5-2'))

    # 집계 파일의 한글 키는 콘솔 인코딩 때문에 깨질 수 있어, 알려진 이름만 골라 나머지를 "미지정"으로 본다.
    known = ('claude-', 'gemini-', 'gpt-', 'opus', 'sonnet', 'haiku', 'fable', 'anthropic/')
    scan = {k: v for k, v in scan.items() if not k.startswith('worker_model:') or k.split(':', 1)[1].startswith(known)}
    count = lambda prefix: sum(v for k, v in scan.items() if k.startswith(prefix))
    agent_all = count('agent_model:')
    agent_none = sum(v for k, v in scan.items() if k.startswith('agent_model:') and not k.split(':', 1)[1].startswith(known))
    scan_rows = [['전체 도구 호출', f'{scan.get("tool_use", 0):,}'],
                 ['<code>sleep</code> · <code>Start-Sleep</code> 명령', f'{scan.get("sleep_cmd", 0):,}'],
                 ['대기 도구 (<code>TaskOutput</code> 등)', f'{count("poll:"):,}'],
                 ['하위 에이전트 호출', f'{agent_all:,}'],
                 ['그중 모델 미지정', f'{agent_none:,}'],
                 ['<code>worker-start --model</code> 명령', f'{count("worker_model:"):,}'],
                 ['한국어 가드의 재작성 요구', f'{scan.get("guard_block", 0):,}']]
    family = lambda name: next((f for f in ('opus', 'sonnet', 'haiku', 'fable') if f in name), '그 밖(Gemini·GPT)')
    picked = {}
    for k, v in scan.items():
        if k.startswith('worker_model:'):
            picked[family(k)] = picked.get(family(k), 0) + v
    chosen = '워커 시작 ' + ', '.join(f'{k} {v}' for k, v in sorted(picked.items(), key=lambda kv: -kv[1]))
    chosen += f'; 하위 에이전트 Opus {scan.get("agent_model:opus", 0)}, Sonnet {scan.get("agent_model:sonnet", 0)}'

    body = f'''
<div class="masthead"><span><strong>TECHNICAL REPORT</strong> &middot; MEASUREMENT STUDY</span><span>{TO}</span></div>
<header class="title-block">
  <h1 class="paper-title">코딩 에이전트의 토큰은 왜 빨리 소진되는가:<br>7일 실측과 하네스 수준 제어 설계</h1>
  <div class="paper-subtitle">Why Coding-Agent Token Budgets Drain: A Seven-Day Measurement and a Harness-Level Control Design</div>
  <div class="authors">Claude (분석 세션; 1차 조사는 Antigravity)</div>
  <div class="affiliations">대상: Claude Code 로컬 사용 기록, {FROM} ~ {TO} ({TO}는 집계 시점까지)</div>
</header>
<main class="two-col">
<div class="abstract-block"><span class="abstract-lead">초록 (Abstract)—</span>7일 동안 API 턴 {turns:,}회, Cache Read {total(days, "cacheReadTokens") / 1e8:.1f}억, Cache Write {total(days, "cacheWriteTokens") / 1e8:.2f}억, Output {total(days, "outputTokens") / 1e4:,.0f}만 토큰이 기록됐다. 요금 배수로 가중하면 Cache Read가 {read_pct:.1f}%로 가장 크고 Cache Write가 {write_pct:.1f}%로 뒤를 잇는다. 500턴 이상 세션은 전체의 {long_n_pct:.1f}%이지만 Cache Read의 {long_read:.1f}%를 차지한다. 모델 사용 규칙은 문서에 있었으나 Opus·Fable이 턴의 {opus_fable:.1f}%였다. 본 보고서는 문서 규칙을 대신할 세 개의 관문(컨텍스트 상한, 모델, 대기)을 제안한다. 관문의 절감률은 아직 측정하지 않았다.</div>
<div class="keywords-block"><span class="abstract-lead">색인어 (Index Terms)—</span>프롬프트 캐시, 컨텍스트 누적, 훅, 하네스, 모델 배정.</div>

<h2 class="sec">I. 서 론</h2>
<p class="no-indent"><span class="dropcap">코</span>딩 에이전트는 호출할 때마다 지금까지의 대화를 다시 보낸다. 캐시는 그 비용을 낮추지만 없애지 않는다. 따라서 대화가 길수록 같은 행동 하나의 값이 커진다. 사용자는 토큰 절약 규칙을 전역 지시 파일에 적어 두었다. 본 보고서는 그 규칙이 지켜졌는지 확인하고, 지켜지지 않는 규칙을 하네스(harness: 에이전트를 감싸 실행을 통제하는 층)로 옮기는 방법을 다룬다.</p>

<h2 class="sec">II. 측정 방법</h2>
<p>토큰 수치는 Orca가 만든 사용량 파일의 일별·세션별 집계를 그대로 합산했다. 일별 수치는 기간 안의 턴만 센다. 세션별 수치는 기간 안에 활동한 세션 {len(sessions):,}개의 <em>전체 수명</em> 합계이므로, 두 합계는 서로 같지 않다. 도구 호출은 최근 7일에 수정된 대화 기록 {scan.get("files", 0):,}개를 읽어 <code>tool_use</code> 식별자로 중복을 뺀 뒤 셌다. 모든 측정은 읽기 전용이다.</p>
<p>가중 비용은 입력 토큰 1개를 1로 두고 Cache Read 0.1, Cache Write 5분 1.25, Cache Write 1시간 2, Output 5를 곱한 값이다 [1]. 모델 사이의 단가 차이는 반영하지 않았다. 구독 한도가 쓰는 가중치는 공개돼 있지 않으므로 이 값은 대용 지표다.</p>

<h2 class="sec">III. 결 과</h2>
<p><span class="runin">A. 일별 사용량과 비용 구성.</span> Fig. 1(a)는 일별 턴을 모델별로 쌓은 것이다. Fig. 1(b)는 같은 기간의 가중 비용 구성이다. 토큰 개수로는 Cache Read가 압도적이고, 배수를 곱한 뒤에도 가장 크다. Cache Write 가운데 1시간 유지분은 {share(total(days, "cacheWrite1hTokens"), total(days, "cacheWriteTokens")):.1f}%였다.</p>
{figure(1, fig_daily(days), '<strong>(a)</strong> 일별 API 턴(막대 위 숫자는 천 턴). <strong>(b)</strong> 요금 배수를 곱한 토큰 종류별 비중.')}
<p><span class="runin">B. 모델별 분포.</span> Table I은 모델별 합계다. 가중 비중은 모델 단가를 넣지 않은 값이므로, 단가가 높은 모델의 실제 부담은 이 표보다 크다. 백그라운드 봇은 {total(bots, "turnCount"):,}턴으로 전체의 {share(total(bots, "turnCount"), turns):.1f}%였고, Cache Write는 {share(total(bots, "cacheWriteTokens"), total(days, "cacheWriteTokens")):.1f}%였다.</p>
{table("I", "모델별 7일 합계 (토큰 단위: 백만)", ["모델", "턴", "턴 비중", "Cache Read", "Cache Write", "Output", "가중 비중"], model_rows, span=True)}
<p><span class="runin">C. 세션 길이의 집중.</span> 500턴 이상 세션 {len(long_rows)}개는 세션 수의 {long_n_pct:.1f}%다. 이 세션들이 Cache Read의 {long_read:.1f}%, Cache Write의 {long_write:.1f}%, Output의 {long_out:.1f}%를 썼다(Fig. 2). 반대로 10턴 미만 세션은 {share(len(buckets(sessions)[0][1]), len(sessions)):.1f}%였지만 Cache Read는 {share(total(buckets(sessions)[0][1], "totalCacheReadTokens"), total(sessions, "totalCacheReadTokens")):.1f}%에 그쳤다. 짧은 세션은 개수가 많아도 읽기 비용이 작다. 다만 새 세션은 캐시를 새로 쓰므로, 세션을 잘게 나눌수록 좋은 것은 아니다.</p>
{figure(2, fig_pareto(sessions), '세션 길이 구간별 점유율(%). 구간의 값은 각 세션의 전체 수명 합계다.')}
<p><span class="runin">D. 도구 호출과 훅.</span> Table II는 대기와 모델 지정에 관한 호출 수다. 1차 조사는 대기 반복을 큰 원인으로 꼽았으나, 전체 도구 호출에 대한 비율은 {share(scan.get("sleep_cmd", 0) + count("poll:"), scan.get("tool_use", 0)):.1f}%다. 명시적으로 지정한 모델의 분포는 다음과 같다: {chosen}.</p>
{table("II", "최근 7일 기록의 호출 수", ["항목", "횟수"], scan_rows)}

<h2 class="sec">IV. 원인 분석</h2>
<p><em>첫째, 컨텍스트가 커진 채 오래 가는 세션</em>이다. 근거는 Fig. 2의 집중과 Fig. 1(b)의 Cache Read 비중이다. <em>둘째, Cache Write</em>다. 동시에 여러 세션을 열면 세션마다 같은 지시 파일과 도구 정의를 따로 캐시에 쓸 것으로 추정한다. 세션 시작 비용은 따로 재지 않았다. <em>셋째, 고단가 모델</em>이다. 지시 파일이 Fable 배정을 금지했지만 사용자가 직접 고른 세션은 예외이므로, 기록만으로는 위반과 선택을 구분할 수 없다. <em>넷째, 고정 지시문</em>이다. 변경 전 전역 지시 파일은 26,084바이트였고, 별도의 안내문이 입력마다 대화에 더해졌다.</p>

<h2 class="sec">V. 하네스 설계</h2>
<div class="proposition"><span class="proposition-title">설계 명제:</span> 기계가 판정할 수 있는 규칙은 지시문이 아니라 설정과 훅에 둔다. 판정할 수 없는 규칙(예: 작업 단위가 끝났는가)만 지시문에 남긴다.</div>
<p>Fig. 3은 세 관문의 구조다. G1은 설정 한 줄로 자동 요약 시점을 앞당긴다 [2]. 총괄 세션을 닫지 않는다는 기존 규칙과 충돌하지 않고, 이미 있는 요약 직후 인계 훅을 그대로 쓴다. G2는 하위 에이전트 호출과 <code>worker-start</code> 명령을 실행 전에 검사한다 [3]. 훅은 <em>메인 세션의 모델을 바꿀 수 없다</em>. 메인 모델은 사용자가 세션을 열 때 고른다. G3은 대기 명령을 거부하고 대안을 알려 준다. Claude Code의 Bash 도구는 전면 실행의 <code>sleep</code>을 이미 막으므로, G3의 추가 효과는 작을 수 있다.</p>
{figure(3, fig_harness(), '제안하는 세 관문. 실선은 강제 경로, 점선은 권고에 그치는 지시 문서다.')}
{table("III", "습관과 강제 수단", ["습관", "강제 수단", "강제 못 하는 부분"], [
    ["작업 단위가 끝나면 새 세션", "G1 컨텍스트 상한", "작업 단위의 끝은 훅이 판정할 수 없다"],
    ["폴링 대신 완료 알림", "G3 대기 관문", "도구를 번갈아 부르는 대기는 못 잡는다"],
    ["작업별 모델 배정", "G2 모델 관문", "메인 세션 모델, 하위 에이전트의 effort"]], span=True)}

<h2 class="sec">VI. 적용한 조치</h2>
<p>보고서를 쓰면서 두 가지를 적용했다. 입력마다 더해지던 안내문 훅을 세션 시작 훅으로 옮겼다. 전역 지시 파일의 큰 절 세 개를 상세 문서로 원문 그대로 옮기고 요약만 남겨 26,084바이트를 13,736바이트로 줄였다. 백업을 남겼다. 한국어 가드는 시험과 기록을 확인한 뒤 바꾸지 않았다. G1~G3은 아직 적용하지 않았다.</p>

<h2 class="sec">VII. 한 계</h2>
<p>절감 효과는 변경 뒤의 사용량을 아직 재지 않아 알 수 없다. 1차 조사가 제시한 절감률과 동시 세션 최대치는 다시 확인하지 못했으므로 싣지 않았다. Codex와 Antigravity의 사용량은 형식이 달라 이번 비교에서 뺐다. 대화 기록은 설정된 보존 기간 안의 파일만 읽었다.</p>

<h2 class="sec">VIII. 결 론</h2>
<p>비용의 중심은 긴 컨텍스트를 반복해서 읽는 것이다. 따라서 가장 먼저 둘 관문은 컨텍스트 상한이다. 모델 관문은 지시문이 이미 요구하던 것을 강제로 바꾼다. 대기 관문은 측정된 횟수를 보고 마지막에 결정한다. 적용 뒤 7일이 지나면 같은 스크립트로 다시 재어 비교한다.</p>

<h2 class="sec">참고문헌</h2>
<div class="refs">
<div class="ref-item"><span>[1]</span><span>Anthropic, &ldquo;Prompt caching,&rdquo; Claude API 문서.</span></div>
<div class="ref-item"><span>[2]</span><span>Anthropic, &ldquo;Environment variables; Model configuration,&rdquo; code.claude.com/docs.</span></div>
<div class="ref-item"><span>[3]</span><span>Anthropic, &ldquo;Hooks reference,&rdquo; code.claude.com/docs/en/hooks.</span></div>
</div>
</main>'''
    return f'<!DOCTYPE html>\n<html lang="ko"><head><meta charset="UTF-8"><title>토큰 소모 분석</title>\n{style}</head><body>{body}</body></html>\n'


def main():
    here = pathlib.Path(__file__).parent
    # 집계 파일은 콘솔 코드페이지로 저장될 수 있다. 깨진 글자는 키 비교에서 "미지정"으로 처리된다.
    raw = pathlib.Path(sys.argv[1]).read_bytes().decode('utf-8', 'replace')
    scan = json.JSONDecoder().raw_decode(raw[raw.index('{'):])[0]  # 끝에 종료 표시가 붙어 있어도 읽는다
    template = (here.parents[1] / 'packs/paper-report/references/ieee_2col_template.html').read_text('utf-8')
    days, sessions = load()
    assert days and sessions, '기간 안의 사용 기록이 없다'
    (here / 'report.html').write_text(build(days, sessions, scan, template), 'utf-8')
    cost = weighted(days)
    print({k: round(share(v, sum(cost.values())), 1) for k, v in cost.items()})


if __name__ == '__main__':
    main()
