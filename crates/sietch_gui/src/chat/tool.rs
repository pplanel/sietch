//! What a tool call is, for the person reading it: its kind and a one-line headline.

use serde::Deserialize;
use sietch_common::ToolCall;

/// The kind of a tool call, from its name. The six are the daemon's base tools; any other tool is
/// [`ToolKind::Other`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolKind {
    /// Read a file.
    Read,
    /// Create or replace a file.
    Write,
    /// Change part of a file.
    Edit,
    /// List a directory.
    List,
    /// Search the files under a directory.
    Search,
    /// Run a command.
    Shell,
    /// Any tool that is not a base tool.
    Other,
}

impl ToolKind {
    /// The kind of the tool called `name`.
    #[must_use]
    pub fn of(name: &str) -> Self {
        match name {
            "read" => Self::Read,
            "write" => Self::Write,
            "edit" => Self::Edit,
            "list" => Self::List,
            "search" => Self::Search,
            "shell" => Self::Shell,
            _ => Self::Other,
        }
    }
}

/// The fields of a tool's input the headline reads; the rest is ignored.
#[derive(Debug, Default, Deserialize)]
struct Input {
    path: Option<String>,
    command: Option<String>,
    pattern: Option<String>,
}

/// The one line that says what `call` does: the command of a shell call, the pattern and where of
/// a search, the path of the rest. A call whose input cannot be read is named by its tool.
#[must_use]
pub fn headline(call: &ToolCall) -> String {
    let input = serde_json::from_str::<Input>(&call.input).unwrap_or_else(|error| {
        tracing::debug!(%error, tool = %call.name, "a tool input that is not an object");
        Input::default()
    });
    let said = match ToolKind::of(&call.name) {
        ToolKind::Shell => input.command,
        ToolKind::Search => match (input.pattern, input.path) {
            (Some(pattern), Some(path)) => Some(format!("{pattern} in {path}")),
            (pattern, path) => pattern.or(path),
        },
        ToolKind::Read | ToolKind::Write | ToolKind::Edit | ToolKind::List => input.path,
        ToolKind::Other => None,
    };
    said.unwrap_or_else(|| call.name.clone())
}

/// What was given to `call`, as a person reads it: `$ command` for a shell call, the path (or the
/// pattern and where) for the file tools, and the input as the model wrote it for any other tool.
#[must_use]
pub fn input_text(call: &ToolCall) -> String {
    let said = headline(call);
    match ToolKind::of(&call.name) {
        ToolKind::Shell if said != call.name => format!("$ {said}"),
        ToolKind::Other => call.input.clone(),
        _ if said == call.name => call.input.clone(),
        _ => said,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, input: &str) -> ToolCall {
        ToolCall {
            id: "c1".to_owned(),
            name: name.to_owned(),
            input: input.to_owned(),
        }
    }

    #[test]
    fn the_base_tools_have_their_kind_and_the_rest_is_other() {
        assert_eq!(ToolKind::of("shell"), ToolKind::Shell);
        assert_eq!(ToolKind::of("read"), ToolKind::Read);
        assert_eq!(ToolKind::of("diary"), ToolKind::Other);
    }

    #[test]
    fn a_headline_says_what_the_call_does() {
        assert_eq!(
            headline(&call("shell", r#"{"command":"cargo test","cwd":"/work"}"#)),
            "cargo test"
        );
        assert_eq!(
            headline(&call("read", r#"{"path":"/work/Cargo.toml"}"#)),
            "/work/Cargo.toml"
        );
        assert_eq!(
            headline(&call("search", r#"{"path":"/work","pattern":"TODO"}"#)),
            "TODO in /work"
        );
    }

    #[test]
    fn a_call_that_cannot_be_read_is_named_by_its_tool() {
        assert_eq!(headline(&call("shell", "not json")), "shell");
        assert_eq!(headline(&call("diary", r#"{"note":"x"}"#)), "diary");
    }

    #[test]
    fn an_input_reads_as_a_command_a_path_or_what_the_model_wrote() {
        assert_eq!(
            input_text(&call("shell", r#"{"command":"ls -la"}"#)),
            "$ ls -la"
        );
        assert_eq!(
            input_text(&call("read", r#"{"path":"/work/Cargo.toml"}"#)),
            "/work/Cargo.toml"
        );
        assert_eq!(
            input_text(&call("diary", r#"{"note":"x"}"#)),
            r#"{"note":"x"}"#
        );
        assert_eq!(input_text(&call("shell", "not json")), "not json");
    }
}
