/** Whether someone's coding agents can work. `offline` means computers have no internet access here. */
export type CodingState = 'offline' | 'none' | 'signed_out' | 'signed_in';

export const CODING_STATES: Record<CodingState, string> = {
    offline: 'No internet access',
    none: 'Not set up',
    signed_out: 'Not signed in',
    signed_in: 'Signed in',
};

/** Where nanos can have Claude Code work. */
export interface Workplace {
    id: number;
    name: string;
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

interface Start extends Pick<Workplace, 'repository' | 'branch'> {
    /** What the nano called it, for a session that goes on. */
    session?: string | null;
}

/** What work there starts from. */
export function startsFrom({ repository, branch, session }: Start) {
    if (session) {
        return `${repository}: ${session}`;
    }

    return branch ? `${repository}, from ${branch}` : repository;
}
