//! The base tools through their interface, on the local machine inside a temporary directory.

use std::{path::Path, sync::Arc};

use serde_json::json;
use sietch_guardrails::Action;
use sietch_model::ToolCall;
use sietch_tools::{LocalMachine, Tools};

fn tools() -> Tools {
    Tools::new(Arc::new(LocalMachine))
}

fn call(name: &str, input: &serde_json::Value) -> ToolCall {
    ToolCall {
        id: "toolu_1".into(),
        name: name.into(),
        input: input.to_string(),
    }
}

fn at(dir: &Path, name: &str) -> String {
    dir.join(name).display().to_string()
}

#[test]
fn the_tool_list_is_the_six_base_tools_with_valid_schemas() -> anyhow::Result<()> {
    let names: Vec<_> = Tools::specs().into_iter().map(|spec| spec.name).collect();
    assert_eq!(names, ["read", "write", "edit", "list", "search", "shell"]);
    for spec in Tools::specs() {
        let schema: serde_json::Value = serde_json::from_str(&spec.input_schema)?;
        assert_eq!(schema["type"], "object", "{}", spec.name);
    }
    Ok(())
}

#[tokio::test]
async fn writes_reads_and_edits_a_file() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = at(dir.path(), "notes/a.md");
    let tools = tools();

    let written = tools
        .run(&call(
            "write",
            &json!({"path": file, "content": "one\ntwo\nthree\n"}),
        ))
        .await;
    assert!(!written.is_error, "{}", written.content);

    let edited = tools
        .run(&call(
            "edit",
            &json!({"path": file, "old_text": "two", "new_text": "TWO"}),
        ))
        .await;
    assert!(!edited.is_error, "{}", edited.content);

    let read = tools
        .run(&call(
            "read",
            &json!({"path": file, "offset": 2, "limit": 1}),
        ))
        .await;
    assert!(!read.is_error);
    assert_eq!(read.content, "2\tTWO");
    assert_eq!(read.call_id, "toolu_1");
    Ok(())
}

#[tokio::test]
async fn an_edit_whose_text_is_missing_or_ambiguous_is_an_error() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = at(dir.path(), "a.txt");
    std::fs::write(&file, "x x")?;
    let tools = tools();
    let missing = tools
        .run(&call(
            "edit",
            &json!({"path": file, "old_text": "y", "new_text": "z"}),
        ))
        .await;
    assert!(missing.is_error);
    let ambiguous = tools
        .run(&call(
            "edit",
            &json!({"path": file, "old_text": "x", "new_text": "z"}),
        ))
        .await;
    assert!(ambiguous.is_error);
    assert_eq!(std::fs::read_to_string(&file)?, "x x");
    let all = tools
        .run(&call(
            "edit",
            &json!({"path": file, "old_text": "x", "new_text": "z", "replace_all": true}),
        ))
        .await;
    assert!(!all.is_error);
    assert_eq!(std::fs::read_to_string(&file)?, "z z");
    Ok(())
}

#[tokio::test]
async fn lists_and_searches_skipping_hidden_and_build_directories() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::create_dir_all(dir.path().join("src"))?;
    std::fs::create_dir_all(dir.path().join("target"))?;
    std::fs::create_dir_all(dir.path().join(".git"))?;
    std::fs::write(dir.path().join("src/lib.rs"), "fn needle() {}\n")?;
    std::fs::write(dir.path().join("target/out.rs"), "needle\n")?;
    std::fs::write(dir.path().join(".git/HEAD"), "needle\n")?;
    let root = dir.path().display().to_string();
    let tools = tools();

    let listed = tools.run(&call("list", &json!({"path": root}))).await;
    assert_eq!(listed.content, ".git/\nsrc/\ntarget/");

    let found = tools
        .run(&call("search", &json!({"path": root, "pattern": "needle"})))
        .await;
    assert_eq!(
        found.content,
        format!("{}:1:fn needle() {{}}", at(dir.path(), "src/lib.rs"))
    );
    Ok(())
}

#[tokio::test]
async fn runs_a_shell_command_and_reports_how_it_ended() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().display().to_string();
    let tools = tools();
    let ok = tools
        .run(&call(
            "shell",
            &json!({"command": "echo hi; echo oops >&2", "cwd": cwd}),
        ))
        .await;
    assert!(!ok.is_error);
    assert_eq!(ok.content, "exit code: 0\nstdout:\nhi\n\nstderr:\noops\n");
    let failed = tools
        .run(&call("shell", &json!({"command": "exit 3", "cwd": cwd})))
        .await;
    assert!(failed.is_error);
    assert!(
        failed.content.starts_with("exit code: 3"),
        "{}",
        failed.content
    );
    Ok(())
}

#[tokio::test]
async fn bad_input_unknown_tools_and_relative_paths_are_errors_that_never_run() {
    let tools = tools();
    for bad in [
        call("read", &json!({"file": "/x"})),
        call("teleport", &json!({})),
        call("read", &json!({"path": "relative.txt"})),
        ToolCall {
            id: "toolu_1".into(),
            name: "read".into(),
            input: "not json".into(),
        },
    ] {
        let result = tools.run(&bad).await;
        assert!(result.is_error, "{bad:?}");
        assert!(Tools::action(&bad).is_err(), "{bad:?}");
    }
}

#[test]
fn each_call_maps_to_the_action_the_guardrails_judge() -> anyhow::Result<()> {
    assert_eq!(
        Tools::action(&call(
            "edit",
            &json!({"path": "/w/a", "old_text": "a", "new_text": "b"})
        ))?,
        Action::Write {
            path: "/w/a".into()
        }
    );
    assert_eq!(
        Tools::action(&call("shell", &json!({"command": "ls", "cwd": "/w"})))?,
        Action::Run {
            command: "ls".into(),
            cwd: "/w".into()
        }
    );
    Ok(())
}
