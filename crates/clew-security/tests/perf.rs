#![forbid(unsafe_code)]
//! 최악 입력 6종 + `open("aaaa…` 및 추가 지시 2~8의 64KB 반복·대형 스크립트 선형 시간 검증
//! (상시 debug 500ms, `#[ignore]` release 5ms / 대형 현실 스크립트 15ms).

use std::time::{Duration, Instant};

use clew_security::{check_command, check_input, Context, Shell};

const TARGET_64KB: usize = 65_000;

struct PerfCase {
    name: &'static str,
    shell: Shell,
    input: String,
    use_check_input: bool,
    allow_over_64k: bool,
    release_budget_ms: u64,
}

fn repeat_to_limit(unit: &str, max_bytes: usize) -> String {
    unit.repeat(max_bytes / unit.len())
}

fn rep_exact_bytes(unit: &str, target_bytes: usize) -> String {
    let full = unit.repeat(target_bytes / unit.len() + 1);
    let mut end = target_bytes.min(full.len());
    while !full.is_char_boundary(end) {
        end -= 1;
    }
    full[..end].to_string()
}

fn build_realistic_bash_script(blocks: usize) -> String {
    let mut lines = Vec::with_capacity(blocks);
    for i in 0..blocks {
        lines.push(format!(
            "if [ -f \"src/mod{i}/main.py\" ]; then\n  python \"src/mod{i}/main.py\" --name \"item {i}\" > \"out/{i}.log\" 2>&1 || echo \"fail {i}\"\n  grep -n \"error\" \"out/{i}.log\" | sort -u | head -n 5\nfi\nfor f in src/mod{i}/*.txt; do wc -l \"$f\"; done"
        ));
    }
    lines.join("\n")
}

fn build_realistic_ps_script(blocks: usize) -> String {
    let mut lines = Vec::with_capacity(blocks);
    for i in 0..blocks {
        lines.push(format!(
            "$p{i} = Join-Path $root \"mod{i}\"\nif (Test-Path $p{i}) {{ Get-ChildItem $p{i} -Filter *.txt | ForEach-Object {{ Write-Output \"$($_.Name) {i}\" }} }}\nelse {{ Write-Warning \"없음 {i}\"; $miss += \"mod{i}\" }}"
        ));
    }
    lines.join("\n")
}

fn c5(name: &'static str, shell: Shell, input: String) -> PerfCase {
    PerfCase {
        name,
        shell,
        input,
        use_check_input: false,
        allow_over_64k: false,
        release_budget_ms: 5,
    }
}

fn c_script(name: &'static str, shell: Shell, input: String, release_budget_ms: u64) -> PerfCase {
    PerfCase {
        name,
        shell,
        input,
        use_check_input: false,
        allow_over_64k: false,
        release_budget_ms,
    }
}

fn build_worst_inputs() -> Vec<PerfCase> {
    let case_cat_glob = repeat_to_limit("cat .e* ", TARGET_64KB);
    let case_assign_seq = repeat_to_limit("F=.env; ", TARGET_64KB);
    let case_ps_pipe = format!("{}gci a", repeat_to_limit("gci a | ", TARGET_64KB - 8));
    let case_var_expand = format!("F=hello; echo {}", repeat_to_limit("$F ", TARGET_64KB - 16));
    let case_deep_subst = repeat_to_limit("$(", TARGET_64KB);
    let case_long_unquoted = format!("echo {}", "a".repeat(TARGET_64KB - 5));
    let case_open_quote_64k = format!("open(\"{}", "a".repeat(TARGET_64KB - 6));
    let case_unknown_docker = format!("foo {}", repeat_to_limit("docker ", TARGET_64KB - 4));
    let case_unknown_10k_wrap = format!("foo {}", "ssh ".repeat(10_000));

    let mut case_unknown_nested = String::from("echo ok");
    for idx in 0..16 {
        if idx % 2 == 0 {
            case_unknown_nested =
                format!("foo sh -c '{}'", case_unknown_nested.replace('\'', "'\\''"));
        } else {
            case_unknown_nested = format!(
                "foo sh -c \"{}\"",
                case_unknown_nested
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
            );
        }
    }

    let mut nested_join_path = String::from("'.env'");
    for _ in 0..16 {
        nested_join_path = format!("(Join-Path $h {nested_join_path})");
    }
    let case_ps_16_join_path = format!("$f = {nested_join_path}; gc $f");

    let mut nested_echo_subst = String::from(".env");
    for _ in 0..16 {
        nested_echo_subst = format!("$(echo {nested_echo_subst})");
    }
    let case_posix_16_echo = format!("F={nested_echo_subst}; cat $F");
    let case_ps_where_1k = format!("gci{}", " | ? { $_ -ne 'a' }".repeat(1_000));
    let case_one_line_case_1k = format!("case a in {}esac", "a) x;; ".repeat(1_000));
    let case_seq_case_1k = "case a in a) x;; esac; ".repeat(1_000);

    let mut nested_cat_heredoc = String::from("echo ok");
    for idx in 0..16 {
        nested_cat_heredoc = format!("$(cat <<E{idx}\n{nested_cat_heredoc}\nE{idx}\n)");
    }
    let case_16_cat_heredoc = format!("eval \"{nested_cat_heredoc}\"");
    let case_while_read_eval_10k = format!(
        "while read -r l; do eval \"$l\"; done <<'E'\n{}E\n",
        "x\n".repeat(10_000)
    );
    let case_heredoc_10k_vars = format!("bash <<E\n{}E\n", "$X\n".repeat(10_000));

    let mut nested_unquoted_hd_var = String::from("echo ok");
    for idx in 0..16 {
        nested_unquoted_hd_var = format!("$(cat <<E{idx}\n$X\n{nested_unquoted_hd_var}\nE{idx}\n)");
    }
    let case_16_unquoted_hd_var = format!("eval \"{nested_unquoted_hd_var}\"");

    let mut vars_1k = String::with_capacity(4_900);
    for idx in 0..1_000 {
        vars_1k.push_str(&format!("$V{idx}"));
    }
    let case_echo_1k_vars = format!("echo \"{vars_1k}\" | bash");

    let mut cmd_16_for_at = String::from("echo ok");
    for idx in 0..16 {
        let v = (b'a' + (idx % 26) as u8) as char;
        cmd_16_for_at = format!("for %{v} in (a) do @({cmd_16_for_at})");
    }

    let cmd_10k_args = format!("cmd /c echo {}", "a ".repeat(9_999));
    let ps_array_plus_1k = format!("$x = {}@('a'); gc $x", "@('a') + $y + ".repeat(1_000));
    let mut ps_16_assign_foreach = String::from("'a.txt'");
    for idx in 0..16 {
        ps_16_assign_foreach =
            format!("$p{idx} = foreach ($f{idx} in 'a') {{ {ps_16_assign_foreach} }}");
    }
    let ps_herestr_10k_replace_16 = format!(
        "$s = @'\n{}'@\n($s{}) | bash",
        "x\n".repeat(10_000),
        " -replace 'a','b'".repeat(16)
    );
    let xargs_1k_names = format!("ls {}| xargs -I{{}} sh -c 'cat {{}}'", "a ".repeat(1_000));
    let unknown_10k_readers = format!(
        "mytool {}",
        "ln cp mv move ren rename fsutil xcopy ".repeat(1_250)
    );
    let mut posix_16_for_glob = String::from("echo \"$f15\"");
    for idx in (0..16).rev() {
        posix_16_for_glob = format!("for f{idx} in *; do {posix_16_for_glob}; done");
    }

    // 추가 지시 8: 65KB O(N²) 반복 병리 입력 5종 + 42~51KB 현실적 대형 Bash/PowerShell 스크립트
    let slash_dot_cmd_65k = rep_exact_bytes("/.", TARGET_64KB);
    let watch_sh_65k = rep_exact_bytes("watch ", TARGET_64KB);
    let find_exec_sh_65k = rep_exact_bytes("find . -exec ", TARGET_64KB);
    let cmd_c_repeat_65k = rep_exact_bytes("cmd /c ", TARGET_64KB);
    let bash_script_43k = build_realistic_bash_script(190);
    let ps_script_25k = build_realistic_ps_script(130);
    let ps_script_51k = build_realistic_ps_script(260);
    let printf_8k_args: String = (0..8_000).map(|i| format!("w{i} ")).collect();
    let printf_8k =
        format!("printf '%s\\n' {printf_8k_args}| while read -r x; do cat \"$x\"; done");
    let ps_plus_4k = repeat_to_limit("$x=$x+$x;", 4_096);
    let ps_plus_64k = repeat_to_limit("$x=$x+$x;", TARGET_64KB);
    let cd_or_45k = (0..4_500)
        .map(|i| format!("cd d{i}"))
        .collect::<Vec<_>>()
        .join(" || ");

    vec![
        c5("1_cat_glob_64kb", Shell::Posix, case_cat_glob),
        c5("2_var_assign_64kb", Shell::Posix, case_assign_seq),
        c5("3_ps_pipe_64kb", Shell::PowerShell, case_ps_pipe),
        c5("4_var_ref_64kb", Shell::Posix, case_var_expand),
        c5("5_deep_subst_64kb", Shell::Posix, case_deep_subst),
        c5("6_unquoted_long_64kb", Shell::Unknown, case_long_unquoted),
        PerfCase {
            name: "7_open_quote_64kb",
            shell: Shell::Unknown,
            input: case_open_quote_64k,
            use_check_input: true,
            allow_over_64k: false,
            release_budget_ms: 5,
        },
        c5("8_unknown_docker_64kb", Shell::Posix, case_unknown_docker),
        c5(
            "9_unknown_10k_wrappers",
            Shell::Posix,
            case_unknown_10k_wrap,
        ),
        c5("10_unknown_nested_sh_c", Shell::Posix, case_unknown_nested),
        c5(
            "11_bash_dash_o_10k",
            Shell::Posix,
            format!("bash {}", "-o ".repeat(10_000)),
        ),
        c5(
            "12_bash_bundle_o_10k",
            Shell::Posix,
            format!("bash -{}", "o".repeat(10_000)),
        ),
        c5(
            "13_curl_at_10k",
            Shell::Posix,
            format!("curl -d {}", "@".repeat(10_000)),
        ),
        c5(
            "14_bash_script_10k_bash",
            Shell::Posix,
            format!("bash x.sh {}", "bash ".repeat(10_000)),
        ),
        c5(
            "15_su_10k_me",
            Shell::Posix,
            format!("su {}", "me ".repeat(10_000)),
        ),
        c5(
            "16a_bash_10k_herestring_op",
            Shell::Posix,
            format!("bash {}", "<<< ".repeat(10_000)),
        ),
        c5(
            "16b_bash_herestring_64kb",
            Shell::Posix,
            repeat_to_limit("bash <<< ", TARGET_64KB),
        ),
        c5(
            "17_tar_10k_T",
            Shell::Posix,
            format!("tar {}", "T".repeat(10_000)),
        ),
        c5(
            "18a_var_double_64kb",
            Shell::Posix,
            format!("F=ab; {}", repeat_to_limit("F=$F$F;", TARGET_64KB - 8)),
        ),
        PerfCase {
            name: "18b_var_double_10k_raw",
            shell: Shell::Posix,
            input: "F=$F$F; ".repeat(10_000),
            use_check_input: false,
            allow_over_64k: true,
            release_budget_ms: 5,
        },
        c5(
            "19a_ps_plus_eq_64kb",
            Shell::PowerShell,
            repeat_to_limit("$a+='.env';", TARGET_64KB),
        ),
        PerfCase {
            name: "19b_ps_plus_eq_10k_raw",
            shell: Shell::PowerShell,
            input: "$a += '.env'; ".repeat(10_000),
            use_check_input: false,
            allow_over_64k: true,
            release_budget_ms: 5,
        },
        c5(
            "20_ps_16_nested_join_path",
            Shell::PowerShell,
            case_ps_16_join_path,
        ),
        c5(
            "21_posix_16_nested_echo_subst",
            Shell::Posix,
            case_posix_16_echo,
        ),
        c5("22_ps_where_ne_1k", Shell::PowerShell, case_ps_where_1k),
        c5(
            "23a_case_1k_arms_oneline",
            Shell::Posix,
            case_one_line_case_1k,
        ),
        c5("23b_case_1k_seq_oneline", Shell::Posix, case_seq_case_1k),
        c5(
            "24_16_nested_cat_heredoc",
            Shell::Posix,
            case_16_cat_heredoc,
        ),
        c5(
            "25_while_read_eval_10k_lines",
            Shell::Posix,
            case_while_read_eval_10k,
        ),
        c5(
            "26_bash_heredoc_10k_var_lines",
            Shell::Posix,
            case_heredoc_10k_vars,
        ),
        c5(
            "27_16_unquoted_heredoc_with_var",
            Shell::Posix,
            case_16_unquoted_hd_var,
        ),
        c5("28_echo_1k_vars_pipe_bash", Shell::Posix, case_echo_1k_vars),
        c5("29_cmd_16_for_do_at_paren", Shell::Cmd, cmd_16_for_at),
        c5("30_cmd_c_10k_args", Shell::Cmd, cmd_10k_args),
        c5("31_ps_array_plus_1k", Shell::PowerShell, ps_array_plus_1k),
        c5(
            "32_ps_16_assign_foreach",
            Shell::PowerShell,
            ps_16_assign_foreach,
        ),
        c5(
            "33_ps_herestr_10k_replace_16",
            Shell::PowerShell,
            ps_herestr_10k_replace_16,
        ),
        c5("34_xargs_1k_names", Shell::Posix, xargs_1k_names),
        c5("35_unknown_10k_readers", Shell::Posix, unknown_10k_readers),
        c5("36_posix_16_for_glob", Shell::Posix, posix_16_for_glob),
        c5("37_slash_dot_cmd_65kb", Shell::Cmd, slash_dot_cmd_65k),
        c5("38_watch_repeat_sh_65kb", Shell::Posix, watch_sh_65k),
        c5(
            "39_find_exec_repeat_sh_65kb",
            Shell::Posix,
            find_exec_sh_65k,
        ),
        c5(
            "40a_cmd_c_repeat_cmd_65kb",
            Shell::Cmd,
            cmd_c_repeat_65k.clone(),
        ),
        c5(
            "40b_cmd_c_repeat_ps_65kb",
            Shell::PowerShell,
            cmd_c_repeat_65k,
        ),
        c_script(
            "41a_bash_realistic_43kb_sh",
            Shell::Posix,
            bash_script_43k.clone(),
            15,
        ),
        c_script(
            "41b_bash_realistic_43kb_unknown",
            Shell::Unknown,
            bash_script_43k,
            15,
        ),
        c_script(
            "42a_ps_realistic_25kb_130blk",
            Shell::PowerShell,
            ps_script_25k,
            15,
        ),
        c_script(
            "42b_ps_realistic_51kb_260blk",
            Shell::PowerShell,
            ps_script_51k,
            15,
        ),
        c5("43a_printf_8k_sh", Shell::Posix, printf_8k.clone()),
        c5("43b_printf_8k_unknown", Shell::Unknown, printf_8k),
        c5("44a_ps_self_plus_4kb", Shell::PowerShell, ps_plus_4k),
        c5("44b_ps_self_plus_64kb", Shell::PowerShell, ps_plus_64k),
        c5("45_cd_or_chain_45kb", Shell::Posix, cd_or_45k),
    ]
}

// 시간 한도를 재는 시험이라 시계를 읽는다. 엔진 본체의 금지는 그대로다.
#[allow(clippy::disallowed_methods)]
#[test]
fn worst_case_64kb_inputs_finish_within_debug_budget() {
    let warm_ctx = Context {
        shell: Shell::Posix,
        cwd: Some("D:/w/proj"),
        workspace: Some("D:/w/proj"),
        home: Some("D:/h"),
        temp: Some("D:/t"),
    };
    let _ = check_command("echo ok", &warm_ctx);

    let budget = Duration::from_millis(500);
    for case in build_worst_inputs() {
        if !case.allow_over_64k {
            assert!(
                case.input.len() <= 65_536,
                "{} 길이가 65536바이트를 넘으면 크기 한도로 조기 종료됨 ({}B)",
                case.name,
                case.input.len()
            );
        }
        let ctx = Context {
            shell: case.shell,
            cwd: Some("D:/w/proj"),
            workspace: Some("D:/w/proj"),
            home: Some("D:/h"),
            temp: Some("D:/t"),
        };
        let start = Instant::now();
        let _ = if case.use_check_input {
            check_input(&case.input, &ctx)
        } else {
            check_command(&case.input, &ctx)
        };
        let elapsed = start.elapsed();
        assert!(
            elapsed <= budget,
            "{} ({}B) 판정 시간 초과: {elapsed:?} > {budget:?}",
            case.name,
            case.input.len()
        );
    }
}

// 시간 한도를 재는 시험이라 시계를 읽는다. 엔진 본체의 금지는 그대로다.
#[allow(clippy::disallowed_methods)]
#[test]
#[ignore = "release 모드 5ms 기준 측정용: cargo test -p clew-security --release -- --ignored --nocapture"]
fn release_worst_case_64kb_inputs_under_5ms() {
    let warm_ctx = Context {
        shell: Shell::Posix,
        cwd: Some("D:/w/proj"),
        workspace: Some("D:/w/proj"),
        home: Some("D:/h"),
        temp: Some("D:/t"),
    };
    let _ = check_command("echo ok", &warm_ctx);

    let mut slow_cases = Vec::new();
    for case in build_worst_inputs() {
        let budget = Duration::from_millis(case.release_budget_ms);
        let ctx = Context {
            shell: case.shell,
            cwd: Some("D:/w/proj"),
            workspace: Some("D:/w/proj"),
            home: Some("D:/h"),
            temp: Some("D:/t"),
        };
        let _ = if case.use_check_input {
            check_input(&case.input, &ctx)
        } else {
            check_command(&case.input, &ctx)
        };
        let mut samples = Vec::with_capacity(5);
        for _ in 0..5 {
            let start = Instant::now();
            let _ = if case.use_check_input {
                check_input(&case.input, &ctx)
            } else {
                check_command(&case.input, &ctx)
            };
            samples.push(start.elapsed());
        }
        samples.sort();
        let median = samples[2];
        println!(
            "PERF_64KB: {} ({}B, budget={}ms) median={:.3}ms max={:.3}ms",
            case.name,
            case.input.len(),
            case.release_budget_ms,
            median.as_secs_f64() * 1000.0,
            samples[4].as_secs_f64() * 1000.0
        );
        if median > budget {
            slow_cases.push(format!(
                "{}: {median:?} > {}ms",
                case.name, case.release_budget_ms
            ));
        }
    }
    assert!(
        slow_cases.is_empty(),
        "release 판정 중앙값이 예산 시간을 초과한 입력: {slow_cases:?}"
    );
}
