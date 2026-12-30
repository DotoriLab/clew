#![forbid(unsafe_code)]
//! `clew` 순수 Rust 전면 CLI 진입점 (V4-02 · V7-02): 31개 전 명령 네이티브 핸들러 직접 분기.

mod cli;
mod commands;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_parity;
#[cfg(test)]
mod tests_parity_v4b;
#[cfg(test)]
mod tests_parity_v4b_doc;
#[cfg(test)]
mod tests_v4c;
#[cfg(test)]
mod tests_v5_w4;
#[cfg(test)]
mod tests_v5_w4_review;
#[cfg(test)]
mod tests_v6_w3;
#[cfg(test)]
mod tests_v6_w3_review;

fn main() {
    #[cfg(windows)]
    std::env::set_var("NoDefaultCurrentDirectoryInExePath", "1");

    let argv: Vec<String> = std::env::args().skip(1).collect();
    let code = cli::run_main(&argv);
    std::process::exit(code);
}
