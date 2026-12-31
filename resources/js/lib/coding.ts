/** Whether someone's coding agents can work. `offline` means computers have no internet access here. */
export type CodingState = 'offline' | 'none' | 'ready';

export type CodingAgent = 'claude' | 'codex' | 'grok' | 'vibe';

/** Opens the terminal of someone's coding computer to sign in to the agent that follows. */
export const SIGN_IN_PATH = '/settings/coding/terminal?sign_in=';

/** What takes so long until that's there. */
export const STARTING =
    'Connecting. If the coding computer is off, it starts first, which can take a few minutes.';

const BY_LINK = 'Open the link it shows, sign in there, and enter the code from here.';

interface About {
    name: string;
    /** Its file in `public/apps/`. */
    logo: string;
    plan: string;
    signIn: string;
}

/** Where someone sees and changes their code workplaces. */
export const WORKPLACES_PATH = '/settings/coding#workplaces';

export const AGENTS: Record<CodingAgent, About> = {
    claude: {
        name: 'Claude Code',
        logo: 'claude-code',
        plan: 'Counts towards your Claude plan.',
        signIn: 'Open the link it shows, sign in there, and paste the code here if it asks for one.',
    },
    codex: {
        name: 'Codex',
        logo: 'codex',
        plan: 'Counts towards your ChatGPT plan.',
        signIn: `${BY_LINK} If OpenAI refuses, turn on device codes in ChatGPT’s security settings first.`,
    },
    grok: {
        name: 'Grok Build',
        logo: 'grok-build',
        plan: 'Counts towards your account with xAI.',
        signIn: BY_LINK,
    },
    vibe: {
        name: 'Mistral Vibe',
        logo: 'mistral-vibe',
        plan: 'Counts towards your account with Mistral.',
        signIn: 'Choose “Sign in with a device code”, and open the link it shows.',
    },
};

export const AGENT_KEYS = Object.keys(AGENTS) as CodingAgent[];

/** Where nanos can have a coding agent work. */
export interface Workplace {
    id: number;
    name: string;
    agent: CodingAgent;
    /** On GitHub, such as `mara/shop`. */
    repository: string;
    /** Nothing for the repository's own default. */
    branch: string | null;
    /** What nanos should know about it. */
    note: string;
    all_nanos: boolean;
    nano_ids: number[];
    asks: boolean;
    /** Whether nanos have the agent fix what's in the way of its pull requests, and say when one is ready. */
    follows_pulls: boolean;
}

interface Start extends Pick<Workplace, 'agent' | 'repository' | 'branch'> {
    /** What the nano called it, for a session that goes on. */
    session?: string | null;
}

/** Who works there, and what that starts from. */
export function startsFrom({ agent, repository, branch, session }: Start) {
    const where = `${AGENTS[agent].name}, in ${repository}`;

    if (session) {
        return `${where}: ${session}`;
    }

    return branch ? `${where}, from ${branch}` : where;
}

/** What a nano wants a new code workplace to be like, with what it is where the nano said nothing. */
export function newWorkplace(asked: Record<string, unknown>): Record<string, string> {
    return {
        Agent: agentName(asked.coding_agent),
        Repository: said(asked.repository),
        'Starts from': said(asked.branch) || DEFAULT_BRANCH,
        ...(said(asked.note) && { 'What nanos should know': said(asked.note) }),
        'Who may use it': whoCodes({ ...asked, all_nanos: true }) ?? '',
        'Asks you': whenAsked(asked.asks_before_each_task !== false),
        'Follows pull requests': whetherFollowed(asked.follows_pull_requests === true),
    };
}

/** What a nano wants to change about a code workplace. */
export function workplaceChanges(asked: Record<string, unknown>): Record<string, string> {
    const { new_name: name, coding_agent: agent, repository, branch, note } = asked;
    const asks = asked.asks_before_each_task;
    const follows = asked.follows_pull_requests;
    const who = whoCodes(asked);

    return {
        ...(typeof name === 'string' && { 'New name': name }),
        ...(typeof agent === 'string' && { Agent: agentName(agent) }),
        ...(typeof repository === 'string' && { Repository: repository }),
        ...(typeof branch === 'string' && { 'Starts from': branch.trim() || DEFAULT_BRANCH }),
        ...(typeof note === 'string' && { 'What nanos should know': note.trim() || 'Nothing' }),
        ...(who && { 'Who may use it': who }),
        ...(typeof asks === 'boolean' && { 'Asks you': whenAsked(asks) }),
        ...(typeof follows === 'boolean' && { 'Follows pull requests': whetherFollowed(follows) }),
    };
}

const DEFAULT_BRANCH = 'The repository’s default branch';

const said = (value: unknown) => (typeof value === 'string' ? value.trim() : '');

function agentName(agent: unknown): string {
    return AGENT_KEYS.includes(agent as CodingAgent)
        ? AGENTS[agent as CodingAgent].name
        : said(agent);
}

function whenAsked(asks: boolean): string {
    return asks ? 'Before each task' : 'Never before a task';
}

function whetherFollowed(follows: boolean): string {
    return follows ? 'Fixes them up to three times in a row' : 'Only when you ask';
}

/** `read_who` in `src/ai/tools/coding.rs` reads the same two inputs. */
function whoCodes({ all_nanos: all, only_nanos: only }: Record<string, unknown>) {
    if (Array.isArray(only) && only.length > 0) {
        return `Only ${only.map(String).join(', ')}`;
    }

    return all === true ? 'All your nanos' : undefined;
}
