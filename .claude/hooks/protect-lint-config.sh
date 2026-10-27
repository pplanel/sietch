#!/usr/bin/env bash
# PreToolUse hook for Edit|Write: block changes to the lint sections of any Cargo.toml.
# Dependency edits pass. Exit 2 blocks the call and shows stderr to the agent.
set -euo pipefail

input=$(cat)
file=$(jq -r '.tool_input.file_path // empty' <<<"$input")

case "$(basename -- "$file")" in
Cargo.toml) ;;
*) exit 0 ;;
esac

# Prints the [lints] / [workspace.lints*] tables of a Cargo.toml read on stdin.
lint_tables() {
    awk '
        /^\[/ { in_lints = ($0 ~ /^\[(workspace\.)?lints(\.|\])/) }
        in_lints { print }
    '
}

block() {
    echo "Blocked: this change touches the lint sections of $file." >&2
    echo "Fix the code, not the rule. See .claude/rules/lint-config.md; ask Pedro if a lint seems wrong." >&2
    exit 2
}

tool=$(jq -r '.tool_name' <<<"$input")
case "$tool" in
Edit)
    old=$(jq -r '.tool_input.old_string // ""' <<<"$input")
    new=$(jq -r '.tool_input.new_string // ""' <<<"$input")
    if grep -Eq '^\s*\[(workspace\.)?lints' <<<"$old"$'\n'"$new"; then
        block
    fi
    # An edit inside an existing lint table has no header in its strings: compare the file
    # before and after applying it.
    if [ -f "$file" ]; then
        before=$(lint_tables <"$file")
        replace_all=$(jq -r '.tool_input.replace_all // false' <<<"$input")
        after=$(
            OLD="$old" NEW="$new" ALL="$replace_all" awk '
                BEGIN { RS = "\001"; old = ENVIRON["OLD"]; new = ENVIRON["NEW"]; all = ENVIRON["ALL"] }
                {
                    out = ""; rest = $0
                    while ((i = index(rest, old)) > 0 && old != "") {
                        out = out substr(rest, 1, i - 1) new
                        rest = substr(rest, i + length(old))
                        if (all != "true") break
                    }
                    printf "%s%s", out, rest
                }
            ' "$file" | lint_tables
        )
        [ "$before" = "$after" ] || block
    fi
    ;;
Write)
    if [ -f "$file" ]; then
        before=$(lint_tables <"$file")
        after=$(jq -r '.tool_input.content // ""' <<<"$input" | lint_tables)
        [ "$before" = "$after" ] || block
    fi
    ;;
esac
exit 0
