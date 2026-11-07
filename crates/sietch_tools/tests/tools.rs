//! The base tools through their interface, on the local machine inside a temporary directory.

use std::{path::Path, sync::Arc};

use serde_json::json;
use sietch_common::AgentId;
use sietch_guardrails::{Decision, Guardrails};
use sietch_model::ToolCall;
use sietch_tools::{InMemorySystem, LocalMachine, Tools};

fn tools() -> Tools {
    Tools::new(Arc::new(LocalMachine), Guardrails::default())
}

/// The tools on the local machine, judged by a base that allows everything under `root`.
fn tools_allowing(root: &Path) -> anyhow::Result<Tools> {
    let base = json!({"rules": [{"effect": "allow", "under": root}]}).to_string();
    Ok(Tools::new(
        Arc::new(LocalMachine),
        Guardrails::from_json(&base)?,
    ))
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
        format!(
            "{}:1:fn needle() {{}}",
            at(&dir.path().canonicalize()?, "src/lib.rs")
        )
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
async fn bad_input_unknown_tools_and_relative_paths_are_errors_that_never_run() -> anyhow::Result<()>
{
    let tools = tools_allowing(Path::new("/"))?;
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
        assert!(
            matches!(tools.judge(AgentId::Liet, &bad).await, Decision::Deny(_)),
            "{bad:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_symlink_out_of_the_allowed_root_is_judged_where_it_lands() -> anyhow::Result<()> {
    let allowed = tempfile::tempdir()?;
    let outside = tempfile::tempdir()?;
    std::fs::write(outside.path().join("secret"), "s")?;
    std::os::unix::fs::symlink(outside.path(), allowed.path().join("link"))?;
    let tools = tools_allowing(&allowed.path().canonicalize()?)?;

    let through_link = call("read", &json!({"path": allowed.path().join("link/secret")}));
    assert!(matches!(
        tools.judge(AgentId::Liet, &through_link).await,
        Decision::Ask(_)
    ));

    let climbing = call(
        "read",
        &json!({"path": allowed.path().join("link/../../etc/hosts")}),
    );
    assert!(matches!(
        tools.judge(AgentId::Liet, &climbing).await,
        Decision::Ask(_)
    ));

    let inside = allowed.path().join("notes.md");
    std::fs::write(&inside, "n")?;
    assert_eq!(
        tools
            .judge(AgentId::Liet, &call("read", &json!({"path": inside})))
            .await,
        Decision::Allow
    );
    let new_file = call(
        "write",
        &json!({"path": allowed.path().join("new/deep/file"), "content": "x"}),
    );
    assert_eq!(tools.judge(AgentId::Liet, &new_file).await, Decision::Allow);
    Ok(())
}

#[tokio::test]
async fn a_symlink_loop_does_not_trap_the_search() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("a.txt"), "needle\n")?;
    std::os::unix::fs::symlink(dir.path(), dir.path().join("loop"))?;
    let found = tools()
        .run(&call(
            "search",
            &json!({"path": dir.path(), "pattern": "needle"}),
        ))
        .await;
    assert_eq!(found.content.lines().count(), 1, "{}", found.content);
    Ok(())
}

#[tokio::test]
async fn the_tools_run_the_same_on_a_machine_in_memory() {
    let system = Arc::new(InMemorySystem::with_files([("/w/a.md", "one\ntwo")]));
    let tools = Tools::new(system.clone(), Guardrails::default());
    let edited = tools
        .run(&call(
            "edit",
            &json!({"path": "/w/a.md", "old_text": "two", "new_text": "2"}),
        ))
        .await;
    assert!(!edited.is_error, "{}", edited.content);
    assert_eq!(system.file("/w/a.md").as_deref(), Some("one\n2"));
    let listed = tools.run(&call("list", &json!({"path": "/w"}))).await;
    assert_eq!(listed.content, "a.md");
    let shell = tools
        .run(&call("shell", &json!({"command": "ls", "cwd": "/w"})))
        .await;
    assert!(shell.is_error);
}
