//! How each coding agent is installed, signed in and sent off. All of it is fixed text of ours, which runs on
//! someone's coding computer and never on a nano's.

use crate::models::CodingAgent;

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
}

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
    printf '%s' "$task" | claude -p "$@" --output-format json --permission-mode bypassPermissions \
        --strict-mcp-config --settings '{"disableClaudeAiConnectors":true}' --append-system-prompt "$about" \
        >"$out" 2>"$log"
    [ "$(jq -r .is_error "$out" 2>/dev/null)" = false ]
}
answer() { jq -r '.result // empty' "$out"; }"#,
};

/// It names its sessions itself, and says so in the first line of each turn. A first turn that was stopped has
/// said it too, so it's only read once the next one begins.
const CODEX: Program = Program {
    install: "npm install --global --no-fund --no-audit --loglevel=error @openai/codex",
    needs: "npm",
    sign_in: "codex login --device-auth",
    is_signed_in: "timeout 30 codex login status",
    email: "noreply@openai.com",
    turn: r#"turn() {
    local thread="$results/$session.thread" id
    if [ ! -s "$thread" ]; then
        jq -r 'select(.type == "thread.started").thread_id' "$out" 2>/dev/null | head -n 1 >"$thread"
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
    printf '%s' "$task" | grok -p "$@" --output-format json --always-approve --deny MCPTool --no-auto-update \
        --rules "$about" >"$out" 2>"$log"
    [ "$(jq -r .is_error "$out" 2>/dev/null)" = false ]
}
answer() { jq -r '.result // empty' "$out"; }"#,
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
};

fn program(agent: CodingAgent) -> &'static Program {
    match agent {
        CodingAgent::Claude => &CLAUDE,
        CodingAgent::Codex => &CODEX,
        CodingAgent::Grok => &GROK,
        CodingAgent::Vibe => &VIBE,
    }
}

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
        "agent={} name='{}' email={email}\nis_signed_in() {{ {is_signed_in}; }}\n{turn}",
        agent.slug(),
        agent.name()
    )
}
