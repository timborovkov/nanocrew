import { router } from '@inertiajs/react';

import { inBackground } from '@/lib/saves';

const KINDS = ['script', 'promise', 'console', 'missing'] as const;

/** One thing that went wrong in an HTML artifact. */
export interface Problem {
    kind: (typeof KINDS)[number];
    /** A stranger's words, whoever wrote the artifact. */
    says: string;
}

/** What went wrong for whoever is looking, in the newest version. Nobody else gets to see it. */
export interface ArtifactProblems {
    /** Which artifact it's of. */
    page: number;
    revision: number;
    found: Problem[];
}

/** The server keeps no more of one version, and no more of one. */
const MOST = 20;
const MAX_CHARS = 300;
/** Often several go wrong at once, and then they go together. */
const PAUSE = 500;
const WAIT = 10_000;
/** The server only takes so many in a minute, and this gets past that. */
const MOST_TRIES = 8;

/** What a frame says went wrong. */
export function readProblem(problem: unknown): Problem | undefined {
    if (typeof problem !== 'object' || problem === null) {
        return undefined;
    }

    const { kind, says } = problem as Record<string, unknown>;
    const known = KINDS.find((one) => one === kind);
    const text = typeof says === 'string' ? says.slice(0, MAX_CHARS).trim() : '';

    if (!known || !text) {
        return undefined;
    }

    // No JSON on the server can hold half an emoji...
    return { kind: known, says: text.toWellFormed() };
}

const nameOf = ({ kind, says }: Problem) => `${kind} ${says}`;

/** Keeps what went wrong since an artifact started, each once. */
export function createFound() {
    const found = new Map<string, Problem>();

    return {
        all: () => [...found.values()],
        /** Returns whether it's a new one that there's still room for. */
        add: (problem: Problem): boolean => {
            const name = nameOf(problem);

            if (found.has(name) || found.size >= MOST) {
                return false;
            }

            found.set(name, problem);

            return true;
        },
    };
}

interface Ways {
    /** Returns whether it got there. */
    send?: (page: number, revision: number, problems: Problem[]) => Promise<boolean>;
    pause?: number;
    wait?: number;
}

/** Tells the server what went wrong in one version of an artifact. */
export function createReports(
    page: number,
    revision: number,
    { send = post, pause = PAUSE, wait = WAIT }: Ways = {},
) {
    /** By name, because an artifact that loads again says the same again. */
    let waiting = new Map<string, Problem>();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let tries = 0;

    async function go(): Promise<void> {
        clearTimeout(timer);
        timer = undefined;
        const sending = waiting;
        waiting = new Map();

        if (sending.size === 0) {
            return;
        }

        tries += 1;

        if (await send(page, revision, [...sending.values()])) {
            tries = 0;
        } else if (tries < MOST_TRIES) {
            // It takes no more of them at once...
            waiting = new Map([...sending, ...waiting].slice(0, MOST));
            timer ??= setTimeout(() => void go(), wait);
        } else {
            tries = 0;
        }
    }

    return {
        add: (problem: Problem): void => {
            if (waiting.size < MOST) {
                waiting.set(nameOf(problem), problem);
                timer ??= setTimeout(() => void go(), pause);
            }
        },
        /** Whoever looked at it goes on, so what's left goes at once. */
        leave: (): void => {
            void go();
        },
    };
}

function post(page: number, revision: number, problems: Problem[]): Promise<boolean> {
    return new Promise((resolve) => {
        let isDone = false;

        router.post(
            `/pages/${page}/problems`,
            {
                revision,
                problems: problems.map(({ kind, says }) => ({ kind, says })),
            },
            {
                ...inBackground,
                preserveUrl: true,
                only: ['artifactProblems'],
                onSuccess: () => {
                    isDone = true;
                },
                // It would be refused again...
                onError: () => {
                    isDone = true;
                },
                // Nobody asked for this, so nobody hears that it failed...
                onNetworkError: () => false,
                onHttpException: () => false,
                onFinish: () => resolve(isDone),
            },
        );
    });
}

/** What to show of them: nothing about another artifact or version, which may still come. */
export function problemsOf(
    { id, revision }: { id: number; revision: number },
    shown: number,
    problems: ArtifactProblems | null,
): Problem[] {
    const isOfThis = problems?.page === id && problems.revision === revision && shown === revision;

    return isOfThis ? problems.found : [];
}

const WHAT = {
    script: 'Error in a script',
    promise: 'Something failed',
    console: 'The artifact said',
    missing: 'Didn’t load',
};

/** What kind of thing it is. */
export const headingOf = ({ kind }: Problem): string => WHAT[kind];

/** Clear what went wrong. What failed only once would show each time, and the nano would try to fix it. */
export function dismiss(page: number): void {
    router.delete(`/pages/${page}/problems`, {
        ...inBackground,
        preserveUrl: true,
        only: ['artifactProblems'],
        // It comes back if that fails...
        optimistic: (props) => {
            const shown = props.artifactProblems as ArtifactProblems | null | undefined;

            return { artifactProblems: shown && { ...shown, found: [] } };
        },
    });
}

/**
 * What someone sends to have it fixed. It has nothing of the errors and not even the title, because those can be a
 * stranger's words, and what's in a message counts as the person's own. The nano looks them up.
 */
export function askToFix(page: number): string {
    return `Something goes wrong in artifact ${page}. Look at it to see which problems it has, and fix them.`;
}
