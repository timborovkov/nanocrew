---
paths:
    - 'src/actions/{plan_pictures,coding,coding_agents,coding_sessions,coding_steps,workplaces,own_computers,own_commands,pull_requests,pull_comments,github_access}.rs'
    - 'src/services/{own_computers,pull_requests,github}.rs'
    - 'src/ai/tools/{coding,own_computers,pull_requests}.rs'
    - 'src/models/{coding_*,own_*,pull_request,pull_comment}.rs'
    - 'src/http/handlers/{coding_*,own_computer*,pull_comments}.rs'
    - 'link/**'
    - 'resources/js/components/{coding,own-computers}/**'
    - 'resources/js/components/chat/{Coding,Pull,ChangedLines,QuotedLines}*.tsx'
    - 'resources/js/lib/{coding,coding-sessions,pulls,pull-comments,use-pull-comments,own-computers}.ts'
---

# Coding, people's own computers and pull requests

## The coding computer

- Coding agents (`CodingAgent`) such as Claude Code and Codex run on a `CodingComputer`, one for each person, never on a nano's. `actions::coding` has all of it, `actions::coding_agents` what's different for each agent, and `coding::computer_of` only ever takes the person it's for.
- No nano gets a shell or a file there, or its name: the sign-ins are in its home folder, where every command could read it.
- People sign in with the agent's own program, in a terminal. Never take a password, code or token for one ourselves, never read its files, and never save or log what that terminal shows. We only ask the program whether it's signed in.
- Its terminal is always for whoever asks (`coding_terminals`), so its address has no ID. It says which agent to sign in to, and never which command.
- It's a computer without a nano. Whatever goes through all computers has to know that, such as `remove_leftover_computers`, `places::left_in` and `backups`.
- A restored database only keeps those this install already has. A copy would otherwise get into the original's, with the sign-in on it.
- A computer in another place starts empty, so a switch empties `CodingComputer::agents`.
- A nano only hands work over with `start_coding` and `continue_coding`, by the name of a `CodingWorkplace`. `workplaces::usable` is the one place that says which ones it can use, and only for the person it works for. The agent, the repository and the branch come from the workplace, never from that call.
- A nano adds, changes and deletes those for its person with `add_code_workplace` and the like, through `workplaces::set_up`. That always goes to the owner, in every mode (`Reach::SetsUp`), or it could stop itself from being asked. The card says all of it, also what's the usual where the nano said nothing (`newWorkplace` in `lib/coding.ts`). People read "code workplace" everywhere.
- Someone's repositories come from `github_access::repositories`, for them or for a nano that may use the connection. The token only goes to GitHub, and what it lists counts as outside content for a nano.
- A nano that can't use an agent is told what's missing (`Coding::guide`), or it says that there are none.
- Whether that asks is up to the workplace (`Reach::Codes`), in every mode, and no rule allows it for all.
- What runs there is the fixed script in `actions::coding_sessions`, with what `coding_agents` has for the agent, and everything else as quoted arguments. No agent gets MCP servers or its account's apps. Try a new one with a repository that names an MCP server, and see that it doesn't start.
- Codex also makes pictures there, without a workplace: [Models](models.md) has the rules for that.
- What an agent said is outside content, and a session belongs to its person and nano. Whatever ends a nano's work ends its sessions too (`coding_sessions::stopped` and `stopped_all`).
- A nano only follows a pull request where the workplace says so (`follows_pulls`, off by default), and only one its agent opened (`CodingSession::pull_request_id`). It hears of failed checks and conflicts once for each commit, and of a review once (`InTheWay`). All of that counts together: after `MAX_FIXES` times in a row its owner has to look. That it's ready to merge, it hears once each time its agent worked on it. Whatever ends its sessions also empties `pull_request_id`.
- Only a review by someone who may write to the repository leads to a fix, and GitHub is asked about each one (`pull_requests::can_write`). What it says beside a review, such as `MEMBER`, isn't enough. Where it says nothing, a review only counts if it did before, and the pull request isn't ready either.
- What a review, a check or a conflict says never goes to the nano, only our own words with the review's ID. The agent is told to read exactly that one, because strangers may have written the others.
- What a card shows of a workplace is what a yes is for (`Reviewed::workplace`), and a session keeps the agent and the repository it began with.
- Everything one turn does there carries the session's `mark`, and `halt` ends all of that, also what was only about to begin. So use that, never only the command.
- What an agent does is only for its person: its line, its panel and its steps (`coding_steps::shown` and `open`). No model gets a step, not even its nano's. A page hears of one through `Feed::changed_for`, never `changed`.
- Steps are outside content. The page reveals them, and `STEPS` hides the token for GitHub before they leave the computer. Reading them never turns that computer on.
- Stopping one agent goes through `coding_sessions::stop_one`, and only ever by its own `mark`. Whatever else ends one without a word to its nano makes it `quiet`, so `coding_steps::include` says it later.
- An agent that can't show steps, go on or be stopped says so in `coding_agents::can`, and the page goes by that and never by the agent's name.
- `MAX_ROUNDS` for one session and `MAX_TASKS` for all of a nano's count since the owner's last message, not for a chain, because each turn of a goal has a chain of its own. Both count as something gets in line, also if it's an old session's turn. Without either one, a nano and an agent could keep each other going for good.
- `CODING_AGENTS_AT_ONCE` is for each person's coding computer. Agents that work elsewhere get a limit of their own, and never count in `has_room`.
- What there's no room for has its `Errand` in `CodingSession::waiting`, and counts as work wherever something asks or ends it (`command` is there, and empty). Only `start_next`, in the `follow-coding` tick, takes something out of the line, in the transaction that looks for room. It's then never put back, so nothing starts twice.
- The errand is what its owner said yes to, with the branch. `still_ready` looks at everything else again when its turn comes.
- How a session went is only for its person. `coding_sessions::without` keeps it from others' models, and finds it by its first words (`opening`), so those of an agent never change.

## People's own computers

- An `OwnComputer` is one person's, never the space's. `own_computers::usable` is the one place that says which ones a nano can use, and only for the person it works for. A new one is for no nano.
- `own_commands::can_run` says in which runs: a nano's own chat and that person's routines. Never a group, a subagent, another nano's request or a run that looks back.
- Nobody but its owner runs anything there. So `run_on_computer` asks each time or, once its owner turned that off, goes to the checking model, in every mode (`Reach::OnOwnComputer`). No rule allows it, and what a mail, a webhook, GitHub or an artifact's message started always asks.
- A yes counts once, for the exact command on the computer with the key that was shown (`AskedComputer`). The tool compares that again before it sends.
- A command is sent once, with a number that's saved first. After a break, only ask what became of it. Never send one again.
- Whatever ends a nano's work ends its commands there too (`own_commands::stopped`, `stopped_in` and `stopped_all`), and `Aftermath` says it to the computer once that's saved.
- What's said there is outside content, and only for its person (`PERSONAL_TOOLS`). Never log it.
- `carry` answers nobody who hasn't shown a code or that they know our key. A code is only in the answer to whoever made it, never in a prop, a session, a log or a command line.
- A restore keeps only computers that this install still has, with both keys the same.
- `link/src/protocol.rs` is compiled into both sides, and people update the program late. So a change there has to work with the version before, or raise `VERSION`.
- `nanocrew-link` runs as its user, never as root, sends nothing to anyone but its Nanocrew, never updates itself, and ends every command after two minutes without the line.

## Pull requests

- Work on code ends in a pull request that its owner sees as a card: nanos and coding agents are told so (`PULL_REQUESTS` in `ai/nano_agent.rs`, `ABOUT` in `actions::coding_sessions`), and `pull_requests::made_in` and `notice` find those that nobody showed. Whatever else can open one goes through `pull_requests::show`.
- Changed lines can be huge and are someone's code. Never save, cache or log them, and never send them unasked: only `pull_requests::changes` loads them, for the optional prop `changes`, within its limits. What's over them is a link. In the browser only `useChanges` holds them, and only while the panel is open. The one exception is the lines someone comments on, which they send themselves (`actions::pull_comments`).
- In comments on lines, only what the person typed is theirs. Never put the code, or a file's name, into `prompt` or a group message's `text`. They go into `pull_comments`, mark the run and reach a model only through `pull_comments::framed`.
- Comments on lines aren't sent while the pull request is at another commit than the one their writer knows of, or while GitHub can't say, unless they want that.
- A card is only for the run's person (`pull_requests::shown` and `open`), because their token read it. Only tokens that the nano may use for them count (`github_access::readers`).
- A title, a branch and a file's name are a stranger's words. The page reveals them, and no model gets them from us, except the names of files someone commented on.
