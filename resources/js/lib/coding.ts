/** Whether someone's coding agents can work. `offline` means computers have no internet access here. */
export type CodingState = 'offline' | 'none' | 'ready';

export type CodingAgent = 'claude' | 'codex' | 'grok' | 'vibe';

const BY_LINK = 'Open the link it shows, sign in there, and enter the code from here.';

export const AGENTS: Record<CodingAgent, { name: string; plan: string; signIn: string }> = {
    claude: {
        name: 'Claude Code',
        plan: 'Counts towards your Claude plan.',
        signIn: 'Open the link it shows, sign in there, and paste the code here if it asks for one.',
    },
    codex: {
        name: 'Codex',
        plan: 'Counts towards your ChatGPT plan.',
        signIn: `${BY_LINK} If OpenAI refuses, turn on device codes in ChatGPT’s security settings first.`,
    },
    grok: {
        name: 'Grok Build',
        plan: 'Counts towards your account with xAI.',
        signIn: BY_LINK,
    },
    vibe: {
        name: 'Mistral Vibe',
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
