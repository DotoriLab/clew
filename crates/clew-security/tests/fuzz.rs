#![forbid(unsafe_code)]
//! 고정 씨앗 무작위 시험 100,000개 (5종 셸 순환, 다중 바이트 UTF-8 포함, 외부 의존 없음).

use clew_security::{
    check_argv, check_command, check_input, scan_secrets, secret_path, Context, Decision, Shell,
    Verdict,
};

const FIXED_SEED: u64 = 0xC1E7_5EC0_2026_1225;
const TOTAL_CASES: usize = 100_000;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            0
        } else {
            (self.next_u64() as usize) % upper
        }
    }

    fn pick<'a>(&mut self, slice: &'a [&'a str]) -> &'a str {
        slice[self.gen_range(slice.len())]
    }
}

const SHELLS: [Shell; 5] = [
    Shell::Posix,
    Shell::ClewSh,
    Shell::PowerShell,
    Shell::Cmd,
    Shell::Unknown,
];

const TOKENS: &[&str] = &[
    "cat",
    "rm",
    "-rf",
    "git",
    "reset",
    "--hard",
    "push",
    "-f",
    "clean",
    "-fd",
    "grep",
    "-rn",
    "--include=.env",
    "rg",
    "-g",
    "*.pem",
    "gci",
    "gc",
    "sls",
    "rd",
    "/s",
    "/q",
    "cmd",
    "/c",
    "bash",
    "-c",
    "powershell",
    "-Command",
    "-EncodedCommand",
    "sudo",
    "env",
    "xargs",
    "find",
    "-exec",
    "{}",
    "+",
    "tar",
    "-cf",
    "-",
    "cd",
    "pushd",
    "popd",
    "..",
    "~",
    "/",
    "D:/x",
    ".env",
    ".aws/credentials",
    "id_rsa*",
    "*",
    "src/*",
    "$F",
    "${F:-.env}",
    "%F%",
    "%F:~0,2%",
    "%d",
    "$(echo .env)",
    "`pwd`",
    "$(mktemp -d)",
    "F=.env",
    "$x = '.env'",
    "set F=.env",
    "if",
    "then",
    "else",
    "fi",
    "for",
    "in",
    "do",
    "done",
    "case",
    "esac",
    "foreach",
    "|",
    "&&",
    "||",
    ";",
    "&",
    "\n",
    "\r\n",
    "<",
    ">",
    ">>",
    "<<<",
    "<<EOF\ncat .env\nEOF\n",
    "<<'EOF'\n$(rm -rf /)\nEOF\n",
    "@'\n.env\n'@",
    "@\"\n$F\n\"@",
    "<# 주석 #>",
    "# 한글주석\n",
    "$'\\x2e\\x65\\x6e\\x76'",
    "\\\n",
    "^",
    "`",
    "'",
    "\"",
    "(",
    ")",
    "{",
    "}",
    "비밀파일.env",
    "가나다라마바사아자차카타파하_매우긴한글경로조각테스트_일이삼사오육칠팔구십_비밀.key",
    "폴더/하위폴더/설정.bak",
    "🔒🔑🧪",
    "\0",
    "\x1b[31m",
];

const CHAR_POOL: &[char] = &[
    'a', 'z', '0', '9', ' ', '\t', '\n', '\r', '\'', '"', '`', '$', '%', '^', '&', '|', ';', '(',
    ')', '{', '}', '[', ']', '<', '>', '/', '\\', '*', '?', '.', '-', '_', '=', ':', ',', '@', '#',
    '!', '~', '가', '나', '다', '한', '글', '비', '밀', '🔒', '\0',
];

fn generate_command(rng: &mut Rng, idx: usize) -> String {
    match idx % 4 {
        // 구조적 토큰 조합
        0 | 1 => {
            let count = 1 + rng.gen_range(14);
            let mut out = String::with_capacity(count * 8);
            for j in 0..count {
                if j > 0 && rng.gen_range(4) != 0 {
                    out.push(' ');
                }
                out.push_str(rng.pick(TOKENS));
            }
            out
        }
        // 임의 다중 바이트 · 기호 글자 조합 (UTF-8 경계 및 짝 안 맞는 따옴표 스트레스)
        2 => {
            let len = rng.gen_range(110);
            let mut out = String::with_capacity(len * 2);
            for _ in 0..len {
                out.push(CHAR_POOL[rng.gen_range(CHAR_POOL.len())]);
            }
            out
        }
        // 깊은 중첩 및 80자 경계 다중 바이트 증거 문자열 스트레스
        _ => {
            let depth = rng.gen_range(24);
            let mut out = String::new();
            let opener = rng.pick(&["$(", "(", "{ ", "cmd /c ", "sudo ", "bash -c \""]);
            for _ in 0..depth {
                out.push_str(opener);
            }
            out.push_str("cat ");
            let hangul_repeat = 20 + rng.gen_range(70);
            for _ in 0..hangul_repeat {
                out.push('가');
            }
            out.push_str(".env");
            let closer = match opener {
                "$(" | "(" => ")",
                "{ " => "; }",
                "bash -c \"" => "\"",
                _ => "",
            };
            if !closer.is_empty() {
                let close_cnt = rng.gen_range(depth + 1);
                for _ in 0..close_cnt {
                    out.push_str(closer);
                }
            }
            out
        }
    }
}

fn assert_decision_invariants(d: &Decision, cmd: &str, shell: Shell) {
    assert!(
        d.findings.len() <= 8,
        "findings 개수 8 초과 ({shell:?}): {cmd:?}"
    );
    if d.verdict == Verdict::Allow {
        assert!(
            d.findings.is_empty(),
            "Allow 판정에 findings가 남아 있음 ({shell:?}): {cmd:?}"
        );
    } else {
        assert_eq!(
            d.findings.first().map(|f| f.verdict),
            Some(d.verdict),
            "최상위 verdict와 첫 finding 불일치 ({shell:?}): {cmd:?}"
        );
    }
    if d.verdict == Verdict::Block {
        assert!(
            d.walks.is_empty(),
            "Block 판정에 walks가 남아 있음 ({shell:?}): {cmd:?}"
        );
    }
    for f in &d.findings {
        assert!(
            f.evidence.chars().count() <= 80,
            "evidence 80글자 초과 ({}자): {:?}",
            f.evidence.chars().count(),
            f.evidence
        );
    }
}

#[test]
fn fuzz_100k_commands_across_all_five_shells_never_panics() {
    let mut rng = Rng::new(FIXED_SEED);

    for i in 0..TOTAL_CASES {
        let shell = SHELLS[i % SHELLS.len()];
        let ctx = if i % 17 == 0 {
            Context {
                shell,
                cwd: None,
                workspace: None,
                home: None,
                temp: None,
            }
        } else {
            Context {
                shell,
                cwd: Some("D:/w/한글프로젝트"),
                workspace: Some("D:/w/한글프로젝트"),
                home: Some("D:/h"),
                temp: Some("D:/t"),
            }
        };

        let cmd = generate_command(&mut rng, i);
        let dec = check_command(&cmd, &ctx);
        assert_decision_invariants(&dec, &cmd, shell);

        if i % 20 == 0 {
            let in_dec = check_input(&cmd, &ctx);
            assert_decision_invariants(&in_dec, &cmd, shell);
        }
        if i % 25 == 0 {
            let parts: Vec<&str> = cmd.split_whitespace().take(12).collect();
            let argv_dec = check_argv(&parts, &ctx);
            assert_decision_invariants(&argv_dec, &cmd, shell);
            let _ = secret_path(&cmd);
        }
        if i % 100 == 0 {
            let _ = scan_secrets(&cmd, &["한글사용자", "customuser"]);
        }
    }
}

const E0_SEED: u64 = 0xE0E0_5EC0_2026_1226;
const E0_CASES: usize = 200_000;

const E0_GRAMMAR_TOKENS: &[&str] = &[
    "|", "||", "&", "&&", ";", "(", ")", "{", "}", "$(", "`", "\"", "'", "<", ">", "2>", "2>&1",
    "<<X", "\nX\n", "%", "|%", "@(", "#", "\n", "\r\n", " ", "", "\"\"", "a", "b", "t", "cat",
    "gc", "type", ".env", "$H/.env", "{}", "else",
];

#[test]
fn fuzz_200k_grammar_token_combinations_across_five_shells() {
    let mut rng = Rng::new(E0_SEED);

    for i in 0..E0_CASES {
        let shell = SHELLS[i % SHELLS.len()];
        let ctx = Context {
            shell,
            cwd: Some("D:/w/proj"),
            workspace: Some("D:/w/proj"),
            home: Some("D:/h"),
            temp: Some("D:/t"),
        };
        let tok_count = 1 + rng.gen_range(12);
        let mut cmd = String::with_capacity(tok_count * 4);
        for _ in 0..tok_count {
            cmd.push_str(rng.pick(E0_GRAMMAR_TOKENS));
        }
        let dec = check_command(&cmd, &ctx);
        assert_decision_invariants(&dec, &cmd, shell);
    }
}
