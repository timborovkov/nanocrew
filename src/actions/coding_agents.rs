//! How each coding agent is installed, signed in and sent off. All of it is fixed text of ours, which runs on
//! someone's coding computer and never on a nano's.

use serde::Serialize;

use crate::models::CodingAgent;

/// What the page can offer for an agent. One that runs elsewhere, or can't do all of it, says so here.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Can {
    /// Say what it does while it works.
    pub steps: bool,
    /// Be told more in a session that's over.
    pub follow_up: bool,
    /// Be stopped by itself.
    pub stop: bool,
}

struct Program {
    /// Gets it into the home folder. Only what's in there stays when the computer gets a newer image.
    install: &'static str,
    /// What that needs on the computer.
    needs: &'static str,
    sign_in: &'static str,
    /// Succeeds if someone is signed in, and ends with 124 if that took too long to tell. It must cost nothing.
    is_signed_in: &'static str,
    /// Who commits if git doesn't know its owner.
    email: &'static str,
    /// Two functions for the script in `coding_sessions`. `turn` works on `$task` and succeeds if that went well.
    /// It gets how a session is named as its arguments. `answer` prints what the agent said last.
    ///
    /// Nobody is there to answer it, so it does everything without asking. It gets no MCP servers and none of the
    /// apps its owner connected at its company, because a nano could reach those through it.
    turn: &'static str,
    /// Turns one line of what `turn` prints into steps, in jq, for `STEPS` in `coding_steps`. It has `step` from
    /// there. None if the agent only says something at the end.
    ///
    /// Leave out what it thinks, its list of things to do, what its tools answer, and what its own helpers say.
    steps: Option<&'static str>,
}

/// Claude Code and Grok Build print the same kind of messages, and name their tools differently.
const MESSAGES: &str = r#"select(.type == "assistant" and .parent_tool_use_id == null) | .message.content[]?
    | if .type == "text" then .text | step("said")
      elif .type == "tool_use" or .type == "server_tool_use" then .name as $name | (.input // {})
        | (.file_path // .path // .notebook_path // .target_file // .target_directory // "") as $file
        | if $name | IN("Bash", "bash", "run_terminal_command", "run_terminal_cmd") then .command // "" | step("ran")
          elif $name | IN("Edit", "MultiEdit", "Write", "NotebookEdit", "edit", "write", "search_replace")
            then $file | step("changed")
          elif $name | IN("Read", "LS", "read_file", "list_dir") then $file | step("read")
          elif $name | IN("Grep", "Glob", "grep", "glob") then .pattern // .query // "" | step("searched")
          elif $name | IN("WebSearch", "WebFetch", "web_search", "web_fetch")
            then .query // .url // "" | step("looked_up")
          elif $name | IN("TodoWrite", "todo_write", "TaskCreate", "TaskUpdate", "TaskList", "TaskGet") then empty
          else [$name, .description // empty] | join(": ") | step("used")
          end
      else empty
      end"#;

const CLAUDE: Program = Program {
    // Its install script fetches the program itself, and npm only runs one that's named...
    install: "npm install --global --no-fund --no-audit --loglevel=error \
        --allow-scripts=@anthropic-ai/claude-code @anthropic-ai/claude-code",
    needs: "npm",
    sign_in: "claude auth login",
    is_signed_in: r#"( said=$(timeout 30 claude auth status); [ $? != 124 ] || exit 124
        [ "$(printf '%s' "$said" | jq -r .loggedIn)" = true ] )"#,
    email: "noreply@anthropic.com",
    turn: r#"turn() {
    printf '%s' "$task" | claude -p "$@" --output-format stream-json --verbose --permission-mode bypassPermissions \
        --strict-mcp-config --settings '{"disableClaudeAiConnectors":true,"enableArtifact":false}' \
        --append-system-prompt "$about" \
        >"$out" 2>"$log"
    [ "$(result | jq -r .is_error)" = false ]
}
answer() { result | jq -r '.result // ((.errors // []) | join("\n"))'; }"#,
    steps: Some(MESSAGES),
};

/// It names its sessions itself, and says so in the first line of each turn. A first turn that was stopped has
/// said it too, so it's only read once the next one begins, from what `WORK` kept of the one before.
const CODEX: Program = Program {
    install: "npm install --global --no-fund --no-audit --loglevel=error @openai/codex",
    needs: "npm",
    sign_in: "codex login --device-auth",
    is_signed_in: "timeout 30 codex login status",
    email: "noreply@openai.com",
    turn: r#"turn() {
    local thread="$results/$session.thread" id
    if [ ! -s "$thread" ]; then
        jq -r 'select(.type == "thread.started").thread_id' "${out%.out}.before" 2>/dev/null |
            head -n 1 >"$thread"
    fi
    id=$(cat "$thread")
    # Without one it would start over, and know nothing of the task...
    [ -n "$id$is_new" ] || { say never_began; exit; }
    printf '%s\n\n%s' "$about" "$task" | codex exec ${id:+resume} --json --ignore-user-config --disable apps \
        --disable plugins --dangerously-bypass-approvals-and-sandbox ${id:+"$id"} - >"$out" 2>"$log"
}
answer() {
    jq -Rrs '[split("\n")[] | fromjson?]
        | (map(select(.type == "turn.failed").error.message) | last)
            // (map(select(.type == "item.completed").item | select(.type == "agent_message").text) | last)
            // empty' "$out"
}"#,
    // A command is said as it begins, and the rest once it's known what it was...
    steps: Some(
        r#".type as $type | (.item // empty)
    | if .type == "command_execution" and $type == "item.started" then
        .command // "" | (capture("^\\S*sh -l?c (?<quote>[\"'])(?<command>.*)\\k<quote>$"; "p").command // .)
            | step("ran")
      elif $type != "item.completed" then empty
      elif .type == "agent_message" then .text // "" | step("said")
      elif .type == "file_change" then .changes[]?.path // "" | step("changed")
      elif .type == "web_search" then .query // "" | step("looked_up")
      elif .type == "mcp_tool_call" then .tool // "" | step("used")
      else empty
      end"#,
    ),
};

const GROK: Program = Program {
    install: "npm install --global --no-fund --no-audit --loglevel=error @xai-official/grok",
    needs: "npm",
    sign_in: "grok login --device-auth",
    // It succeeds either way, and only says it...
    is_signed_in: r#"( said=$(timeout 30 grok models); [ $? != 124 ] || exit 124
        printf '%s\n' "$said" | grep -Eq '^You are (logged in|authenticated|using) ' )"#,
    // The one it uses itself...
    email: "grok@localhost",
    turn: r#"turn() {
    export GROK_MANAGED_MCPS_ENABLED=false GROK_MANAGED_MCP_GATEWAY_TOOLS_ENABLED=false
    export GROK_CLAUDE_MCPS_ENABLED=false GROK_CURSOR_MCPS_ENABLED=false
    # An older one that's still installed only knows the other, and says nothing until it's done...
    local format=streaming-messages-json
    grok --help 2>/dev/null </dev/null | grep -q "$format" || format=json
    printf '%s' "$task" | grok -p "$@" --output-format "$format" --always-approve --deny MCPTool --no-auto-update \
        --rules "$about" >"$out" 2>"$log"
    [ "$(result | jq -r .is_error)" = false ]
}
answer() { result | jq -r '.result // ((.errors // []) | join("\n"))'; }"#,
    steps: Some(MESSAGES),
};

/// With `--trust` a repository could change its settings. Without it, it leaves out `AGENTS.md` too, so it's told to
/// read that.
const VIBE: Program = Program {
    install: "python3 -m venv ~/.local/share/mistral-vibe \
        && ~/.local/share/mistral-vibe/bin/pip install --quiet --disable-pip-version-check mistral-vibe \
        && mkdir -p ~/.local/bin && ln -sf ~/.local/share/mistral-vibe/bin/vibe ~/.local/bin/vibe",
    needs: "python3",
    sign_in: "vibe --setup",
    // It has no command for this. Without a token to spend it asks no model, and only stops at that limit (3) once
    // it has a key...
    is_signed_in:
        "( VIBE_ENABLE_MCP=false VIBE_ENABLE_CONNECTORS=false timeout 30 vibe -p hi --output text --max-tokens 0
        ended=$?; [ $ended != 124 ] || exit 124; [ $ended = 3 ] )",
    email: "vibe@mistral.ai",
    turn: r#"turn() {
    export VIBE_ENABLE_MCP=false VIBE_ENABLE_CONNECTORS=false
    printf '%s Follow AGENTS.md if there is one.\n\n%s' "$about" "$task" |
        vibe -p "$@" --output text --auto-approve >"$out" 2>"$log"
}
answer() { cat "$out"; }"#,
    // It can print each message too, but nothing says how those look...
    steps: None,
};

fn program(agent: CodingAgent) -> &'static Program {
    match agent {
        CodingAgent::Claude => &CLAUDE,
        CodingAgent::Codex => &CODEX,
        CodingAgent::Grok => &GROK,
        CodingAgent::Vibe => &VIBE,
    }
}

pub fn can(agent: CodingAgent) -> Can {
    Can {
        steps: steps(agent).is_some(),
        follow_up: true,
        stop: true,
    }
}

/// How `STEPS` in `coding_steps` reads what this one prints.
pub fn steps(agent: CodingAgent) -> Option<&'static str> {
    program(agent).steps
}

/// The last line of those that Claude Code and Grok Build print says how it went.
const RESULT: &str = r#"result() {
    jq -c 'select(type == "object" and has("is_error"))' "$out" 2>/dev/null | tail -n 1
}"#;

/// Gets an agent if it isn't there yet, and has it sign someone in.
pub fn sign_in(agent: CodingAgent) -> String {
    let Program {
        install,
        needs,
        sign_in,
        is_signed_in,
        ..
    } = program(agent);
    let (name, command) = (agent.name(), agent.slug());

    format!(
        "if ! command -v {command} >/dev/null; then
    command -v {needs} >/dev/null || {{ echo 'This computer has no {needs}, which {name} needs.'; exit 1; }}
    echo 'Getting {name}. This takes a moment.'
    {{ {install}; }} || exit 1
fi
{sign_in}
echo
{is_signed_in} >/dev/null 2>&1 </dev/null
case $? in
    0) echo 'You are signed in. Close this window to go on.' ;;
    124) echo 'This computer is too busy to tell whether you are signed in. Open this again in a while.' ;;
    *) echo 'You are not signed in yet.' ;;
esac"
    )
}

/// Prints the slug of each agent that someone is signed in to, with a `?` if that took too long to tell. One that
/// isn't there says nothing.
pub fn who_is_signed_in() -> String {
    let checks = CodingAgent::ALL.map(|agent| {
        let is_signed_in = program(agent).is_signed_in;

        let slug = agent.slug();

        format!(
            "{{ {is_signed_in} >/dev/null 2>&1 </dev/null; case $? in 0) echo {slug} ;; 124) echo '{slug}?' ;; esac; }} &"
        )
    });

    format!("{}\nwait", checks.join("\n"))
}

/// What the script in `coding_sessions` has to know of an agent.
pub fn functions(agent: CodingAgent) -> String {
    let Program {
        is_signed_in,
        email,
        turn,
        ..
    } = program(agent);

    format!(
        "agent={} name='{}' email={email}\nis_signed_in() {{ {is_signed_in}; }}\n{RESULT}\n{turn}",
        agent.slug(),
        agent.name()
    )
}
