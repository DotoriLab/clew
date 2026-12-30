#![forbid(unsafe_code)]

mod bench_hook;
mod conformance;
mod conformance_case;
mod conformance_norm;
mod conformance_sandbox;
mod conformance_tree;
mod dist;
mod gen_policy_ts;
mod install;
#[cfg(test)]
mod install_dist_tests;
mod layers;
mod layers_input;
mod pre_commit;
mod verify;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        eprintln!(
            "사용법: cargo xtask <layers | gen-policy-ts | bench-hook | conformance | pre-commit | verify | install | dist>"
        );
        return ExitCode::from(2);
    };
    match cmd {
        "layers" => layers::run(&args[1..]),
        "gen-policy-ts" => gen_policy_ts::run(&args[1..]),
        "bench-hook" => bench_hook::run(&args[1..]),
        "conformance" => conformance::run(&args[1..]),
        "pre-commit" => pre_commit::run(&args[1..]),
        "verify" => verify::run(&args[1..]),
        "install" => install::run(&args[1..]),
        "dist" => dist::run(&args[1..]),
        other => {
            eprintln!("알 수 없는 xtask 하위 명령: {other}");
            ExitCode::from(2)
        }
    }
}
