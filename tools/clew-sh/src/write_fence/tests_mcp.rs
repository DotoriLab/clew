use std::fs;
use std::sync::Arc;

use super::tests::make_temp_world;
use super::{WriteFence, WriteFenceMode};

#[tokio::test]
async fn mcp_server_enforce_mode_blocks_run_and_run_batch_and_records_jsonl() {
    use rmcp::ServiceExt;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let base = make_temp_world("mcp_enforce");
    let repo = base.join("repo");
    let allowed = base.join("allowed_mcp");
    let outside = base.join("outside_mcp");
    let fake_temp = base.join("isolated_temp");
    let log_path = base.join("appdata/fastsh/write_fence.jsonl");
    let metrics_path = base.join("appdata/fastsh/metrics.jsonl");

    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::create_dir_all(&allowed).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(&fake_temp).unwrap();

    let wf = WriteFence::for_test(
        WriteFenceMode::Enforce,
        vec![allowed.clone()],
        fake_temp,
        Some(base.clone()),
        vec!["SampleMcpAcct".to_string()],
        log_path.clone(),
    );
    let mcp = crate::FastshMcp::with_metrics_writer(
        None,
        false,
        wf,
        Arc::new(crate::metrics::MetricsWriter::with_path(metrics_path)),
    );
    let writer = mcp.metrics_writer();

    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server_task = tokio::spawn(async move {
        let svc = mcp.serve(server_io).await.unwrap();
        let _ = svc.waiting().await;
    });

    let (r, mut w) = tokio::io::split(client_io);
    let mut reader = BufReader::new(r);
    let repo_cwd = repo.to_string_lossy().replace('\\', "/");
    let out_f1 = outside
        .join("mcp_run.txt")
        .to_string_lossy()
        .replace('\\', "/");
    let out_f2 = outside
        .join("mcp_subshell.txt")
        .to_string_lossy()
        .replace('\\', "/");
    let ok_f = allowed
        .join("mcp_allowed.txt")
        .to_string_lossy()
        .replace('\\', "/");

    let msgs = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1.0"}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_string(),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "run",
                "arguments": { "cmd": format!("touch '{out_f1}'"), "cwd": repo_cwd }
            }
        })
        .to_string(),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "run_batch",
                "arguments": {
                    "cmds": [format!("(echo SUB_MCP) > '{out_f2}'")],
                    "cwd": repo_cwd
                }
            }
        })
        .to_string(),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "run",
                "arguments": { "cmd": format!("echo OK_MCP > '{ok_f}'"), "cwd": repo_cwd }
            }
        })
        .to_string(),
    ];
    for m in &msgs {
        w.write_all(m.as_bytes()).await.unwrap();
        w.write_all(b"\n").await.unwrap();
    }
    w.flush().await.unwrap();

    let mut resps = Vec::new();
    for _ in 0..4 {
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        resps.push(serde_json::from_str::<serde_json::Value>(&line).unwrap());
    }
    for blocked_id in [2, 3] {
        let v = resps.iter().find(|v| v["id"] == blocked_id).unwrap();
        assert_eq!(v["result"]["isError"], true, "expected error for {v}");
        let text = v["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("[blocked by write-fence"), "text={text}");
    }
    let ok_v = resps.iter().find(|v| v["id"] == 4).unwrap();
    assert_ne!(ok_v["result"]["isError"], true, "expected allow for {ok_v}");

    drop(w);
    drop(reader);
    server_task.await.unwrap();
    writer.shutdown();

    assert!(!outside.join("mcp_run.txt").exists());
    assert!(!outside.join("mcp_subshell.txt").exists());
    assert!(allowed.join("mcp_allowed.txt").is_file());
    let raw_log = fs::read_to_string(&log_path).expect("write_fence.jsonl recorded");
    assert_eq!(raw_log.lines().count(), 2, "{raw_log}");

    let _ = fs::remove_dir_all(&base);
}
