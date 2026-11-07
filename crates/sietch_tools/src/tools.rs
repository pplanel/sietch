//! The base tools: their specs for the model, the action each call asks for, and running it.

use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use serde::Deserialize;
use serde_json::json;
use sietch_common::AgentId;
use sietch_guardrails::{Action, Decision, Replica};
use sietch_model::{ToolCall, ToolResult, ToolSpec};

use crate::LocalSystem;

/// The most text one tool result carries back; the rest is cut and said so.
const MAX_OUTPUT: usize = 30_000;
/// The most lines a search returns.
const MAX_MATCHES: usize = 200;
/// How long a command runs when the call does not say.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
/// The longest a call may ask a command to run.
const MAX_TIMEOUT: Duration = Duration::from_secs(600);

/// A call read and resolved, ready to be judged and run on the same path.
pub struct Prepared {
    call: Call,
    id: String,
    name: String,
}

impl std::fmt::Debug for Prepared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prepared")
            .field("id", &self.id)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// The result of call `id` to tool `name`, cut to size.
fn result(id: String, name: String, outcome: Result<String, String>) -> ToolResult {
    let (content, is_error) = match outcome {
        Ok(content) => (content, false),
        Err(content) => (content, true),
    };
    ToolResult {
        call_id: id,
        name,
        content: truncate(content),
        is_error,
    }
}

/// The base tools, acting on one machine's local system.
#[derive(Debug, Clone)]
pub struct Tools {
    system: Arc<dyn LocalSystem>,
    guardrails: Replica,
}

/// Why a tool call cannot run.
#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    /// No base tool has this name.
    #[error("there is no tool named {0}")]
    Unknown(String),
    /// The input does not fit the tool's schema.
    #[error("invalid input for {tool}: {source}")]
    Input {
        /// The tool.
        tool: &'static str,
        /// The cause.
        #[source]
        source: serde_json::Error,
    },
    /// A path that is not absolute: tools only act on absolute paths, so the guardrails judge
    /// exactly what runs.
    #[error("{0} is not an absolute path")]
    Relative(PathBuf),
    /// Where a path really lands could not be found out.
    #[error("could not resolve {path}")]
    Resolve {
        /// The path.
        path: PathBuf,
        /// The cause.
        #[source]
        source: std::io::Error,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadInput {
    path: PathBuf,
    offset: Option<usize>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteInput {
    path: PathBuf,
    content: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditInput {
    path: PathBuf,
    old_text: String,
    new_text: String,
    #[serde(default)]
    replace_all: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PathInput {
    path: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchInput {
    path: PathBuf,
    pattern: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShellInput {
    command: String,
    cwd: PathBuf,
    timeout_secs: Option<u64>,
}

/// A call, read into its tool's input.
enum Call {
    Read(ReadInput),
    Write(WriteInput),
    Edit(EditInput),
    List(PathInput),
    Search(SearchInput),
    Shell(ShellInput),
}

impl Call {
    /// The path the call acts on: for `shell`, the directory it runs in.
    const fn path_mut(&mut self) -> &mut PathBuf {
        match self {
            Self::Read(ReadInput { path, .. })
            | Self::Write(WriteInput { path, .. })
            | Self::Edit(EditInput { path, .. })
            | Self::List(PathInput { path })
            | Self::Search(SearchInput { path, .. })
            | Self::Shell(ShellInput { cwd: path, .. }) => path,
        }
    }

    /// The action the call asks for.
    fn action(&self) -> Action {
        match self {
            Self::Read(input) => Action::Read {
                path: input.path.clone(),
            },
            Self::Write(WriteInput { path, .. }) | Self::Edit(EditInput { path, .. }) => {
                Action::Write { path: path.clone() }
            }
            Self::List(input) => Action::List {
                path: input.path.clone(),
            },
            Self::Search(input) => Action::Search {
                path: input.path.clone(),
            },
            Self::Shell(input) => Action::Run {
                command: input.command.clone(),
                cwd: input.cwd.clone(),
            },
        }
    }
}

impl Tools {
    /// The base tools acting on `system`, judged by `guardrails` as they are at each call.
    #[must_use]
    pub fn new(system: Arc<dyn LocalSystem>, guardrails: impl Into<Replica>) -> Self {
        Self {
            system,
            guardrails: guardrails.into(),
        }
    }

    /// The base tools as offered to the model, always the same list in the same order.
    #[must_use]
    pub fn specs() -> Vec<ToolSpec> {
        let path = json!({"type": "string", "description": "An absolute path."});
        let spec =
            |name: &str, description: &str, properties: serde_json::Value, required: &[&str]| {
                ToolSpec {
                    name: name.into(),
                    description: description.into(),
                    input_schema: json!({
                        "type": "object",
                        "properties": properties,
                        "required": required,
                        "additionalProperties": false,
                    })
                    .to_string(),
                }
            };
        vec![
            spec(
                "read",
                "Read a text file. Lines come numbered; offset (from 1) and limit pick a range.",
                json!({"path": path, "offset": {"type": "integer", "minimum": 1}, "limit": {"type": "integer", "minimum": 1}}),
                &["path"],
            ),
            spec(
                "write",
                "Create or replace a file with the given content, creating its directories.",
                json!({"path": path, "content": {"type": "string"}}),
                &["path", "content"],
            ),
            spec(
                "edit",
                "Replace old_text with new_text in a file. old_text must occur exactly once, unless replace_all.",
                json!({"path": path, "old_text": {"type": "string"}, "new_text": {"type": "string"}, "replace_all": {"type": "boolean"}}),
                &["path", "old_text", "new_text"],
            ),
            spec(
                "list",
                "List a directory; directories end with a slash.",
                json!({"path": path}),
                &["path"],
            ),
            spec(
                "search",
                "Find the lines holding a text in the files under a directory, skipping hidden, target and node_modules directories.",
                json!({"path": path, "pattern": {"type": "string"}}),
                &["path", "pattern"],
            ),
            spec(
                "shell",
                "Run a command with sh in a directory; returns its exit code, stdout and stderr.",
                json!({"command": {"type": "string"}, "cwd": path, "timeout_secs": {"type": "integer", "minimum": 1}}),
                &["command", "cwd"],
            ),
        ]
    }

    /// Whether `name` is one of the base tools.
    #[must_use]
    pub fn is_base_tool(name: &str) -> bool {
        matches!(
            name,
            "read" | "write" | "edit" | "list" | "search" | "shell"
        )
    }

    /// What the guardrails say about `call` made by `agent`, judged on where its path really
    /// lands, symlinks followed. A call that cannot be read or resolved is refused.
    pub async fn judge(&self, agent: AgentId, call: &ToolCall) -> Decision {
        match self.prepare(call).await {
            Ok(prepared) => self.judge_prepared(agent, &prepared, None),
            Err(error) => Decision::Deny(error.to_string()),
        }
    }

    /// What the guardrails say about `prepared`, made by `agent` for `project`: only that
    /// project's rules apply ahead of the base; without a project, those of the project it falls
    /// in.
    #[must_use]
    pub fn judge_prepared(
        &self,
        agent: AgentId,
        prepared: &Prepared,
        project: Option<&Path>,
    ) -> Decision {
        self.guardrails
            .current()
            .decide_for(agent, &prepared.call.action(), project)
    }

    /// What `prepared` would do, for Pedro to approve: the tool and where it acts (for `shell`,
    /// the command and its directory), never a file's content.
    #[must_use]
    pub fn describe(prepared: &Prepared) -> String {
        match prepared.call.action() {
            Action::Run { command, cwd } => format!("shell `{command}` in {}", cwd.display()),
            action => format!(
                "{} {}",
                prepared.name,
                action.path().unwrap_or_default().display()
            ),
        }
    }

    /// Run `call` on the path it really lands on and say how it went. A call that cannot run, or
    /// that fails, comes back as an error result for the model to read; nothing here fails the
    /// turn. It does not judge the call: the agent judges a [`Prepared`] call and runs that one.
    pub async fn run(&self, call: &ToolCall) -> ToolResult {
        match self.prepare(call).await {
            Ok(prepared) => self.run_prepared(prepared).await,
            Err(error) => result(call.id.clone(), call.name.clone(), Err(error.to_string())),
        }
    }

    /// Run `prepared`, on the very path it was judged on.
    pub async fn run_prepared(&self, prepared: Prepared) -> ToolResult {
        let Prepared { call, id, name } = prepared;
        let outcome = self.execute(call).await;
        result(id, name, outcome)
    }

    /// `call` read as its tool's input, with its path resolved to where it really lands: what
    /// the guardrails judge, Pedro approves and the tool runs.
    ///
    /// # Errors
    /// [`ToolError`] when the call names no base tool, its input does not fit, a path is not
    /// absolute, or it cannot be resolved.
    pub async fn prepare(&self, call: &ToolCall) -> Result<Prepared, ToolError> {
        let mut parsed = parse(call)?;
        let path = parsed.path_mut();
        *path = self
            .system
            .resolve(path)
            .await
            .map_err(|source| ToolError::Resolve {
                path: path.clone(),
                source,
            })?;
        Ok(Prepared {
            call: parsed,
            id: call.id.clone(),
            name: call.name.clone(),
        })
    }

    async fn execute(&self, call: Call) -> Result<String, String> {
        match call {
            Call::Read(input) => {
                let text = self
                    .system
                    .read(&input.path)
                    .await
                    .map_err(|error| failed(&input.path, &error))?;
                let offset = input.offset.unwrap_or(1).max(1);
                let lines = text
                    .lines()
                    .enumerate()
                    .skip(offset - 1)
                    .take(input.limit.unwrap_or(usize::MAX))
                    .map(|(index, line)| format!("{}\t{line}", index + 1))
                    .collect::<Vec<_>>();
                Ok(lines.join("\n"))
            }
            Call::Write(input) => {
                let bytes = input.content.len();
                self.system
                    .write(&input.path, input.content)
                    .await
                    .map_err(|error| failed(&input.path, &error))?;
                Ok(format!("wrote {bytes} bytes to {}", input.path.display()))
            }
            Call::Edit(input) => self.edit(input).await,
            Call::List(input) => {
                let entries = self
                    .system
                    .list(&input.path)
                    .await
                    .map_err(|error| failed(&input.path, &error))?;
                Ok(entries
                    .into_iter()
                    .map(|entry| {
                        if entry.is_dir {
                            format!("{}/", entry.name)
                        } else {
                            entry.name
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            Call::Search(input) => {
                let matches = self
                    .system
                    .search(&input.path, &input.pattern, MAX_MATCHES)
                    .await
                    .map_err(|error| failed(&input.path, &error))?;
                if matches.is_empty() {
                    return Ok("no match".into());
                }
                Ok(matches
                    .into_iter()
                    .map(|found| format!("{}:{}:{}", found.path, found.line, found.text))
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            Call::Shell(input) => self.shell(input).await,
        }
    }

    async fn edit(&self, input: EditInput) -> Result<String, String> {
        let text = self
            .system
            .read(&input.path)
            .await
            .map_err(|error| failed(&input.path, &error))?;
        let found = text.matches(&input.old_text).count();
        if found == 0 || input.old_text.is_empty() {
            return Err(format!("{}: old_text was not found", input.path.display()));
        }
        if found > 1 && !input.replace_all {
            return Err(format!(
                "{}: old_text occurs {found} times; make it unique or set replace_all",
                input.path.display()
            ));
        }
        let edited = text.replace(&input.old_text, &input.new_text);
        self.system
            .write(&input.path, edited)
            .await
            .map_err(|error| failed(&input.path, &error))?;
        Ok(format!(
            "replaced {found} occurrence(s) in {}",
            input.path.display()
        ))
    }

    async fn shell(&self, input: ShellInput) -> Result<String, String> {
        let timeout = input
            .timeout_secs
            .map_or(DEFAULT_TIMEOUT, Duration::from_secs)
            .min(MAX_TIMEOUT);
        let output = self
            .system
            .run(&input.command, &input.cwd, timeout)
            .await
            .map_err(|error| failed(&input.cwd, &error))?;
        let code = output.exit_code.map_or_else(
            || "none (killed by a signal)".to_owned(),
            |code| code.to_string(),
        );
        let report = format!(
            "exit code: {code}\nstdout:\n{}\nstderr:\n{}",
            output.stdout, output.stderr
        );
        if output.exit_code == Some(0) {
            Ok(report)
        } else {
            Err(report)
        }
    }
}

/// How a failure on `path` reads to the model.
fn failed(path: &Path, error: &std::io::Error) -> String {
    format!("{}: {error}", path.display())
}

/// `call`'s input, read as its tool's, with every path absolute.
fn parse(call: &ToolCall) -> Result<Call, ToolError> {
    fn input<'a, T: Deserialize<'a>>(tool: &'static str, text: &'a str) -> Result<T, ToolError> {
        serde_json::from_str(text).map_err(|source| ToolError::Input { tool, source })
    }
    let text = call.input.as_str();
    let parsed = match call.name.as_str() {
        "read" => Call::Read(input("read", text)?),
        "write" => Call::Write(input("write", text)?),
        "edit" => Call::Edit(input("edit", text)?),
        "list" => Call::List(input("list", text)?),
        "search" => Call::Search(input("search", text)?),
        "shell" => Call::Shell(input("shell", text)?),
        other => return Err(ToolError::Unknown(other.to_owned())),
    };
    let mut parsed = parsed;
    let path = parsed.path_mut();
    if !path.is_absolute() {
        return Err(ToolError::Relative(path.clone()));
    }
    Ok(parsed)
}

/// `text`, cut to [`MAX_OUTPUT`] bytes on a character boundary, saying so when it was cut.
fn truncate(mut text: String) -> String {
    if text.len() <= MAX_OUTPUT {
        return text;
    }
    let mut cut = MAX_OUTPUT;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let dropped = text.len() - cut;
    text.truncate(cut);
    // Writing to a `String` cannot fail.
    let _ = write!(text, "\n[cut: {dropped} more bytes]");
    text
}
