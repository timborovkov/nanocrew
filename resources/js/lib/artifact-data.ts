import { router } from '@inertiajs/react';

import { fileSize } from '@/lib/files';
import { inBackground, NOT_SAVED } from '@/lib/saves';

interface Saved {
    /** JSON. */
    value: string;
    version: number;
}

/** What an HTML artifact remembers, as whoever looks at it may see it. */
export interface ArtifactData {
    /** Which artifact it's of. */
    page: number;
    /** What everyone in the space shares. */
    shared: Record<string, Saved>;
    /** What's only theirs. */
    mine: Record<string, Saved>;
    /** When the server read it, in milliseconds. */
    as_of: number;
}

/** What a frame gets to work with. */
export interface Memory {
    page: number;
    data?: ArtifactData;
    /** Not in an older version, which may not know what a newer one saved. */
    canSave: boolean;
}

/** What an open page loads again when an artifact saved something. */
export const DATA_PROPS = ['artifactData'];

/** One thing that an artifact wants to save. */
export interface Save {
    /** What the frame calls it. */
    id: number;
    scope: 'shared' | 'mine';
    key: string;
    /** JSON, or null to delete it. */
    value: string | null;
    /** The version it goes by, or 0 if there was none. */
    version?: number;
}

/** Why it didn't save. The frame has words for each of these. */
type Reason = 'Conflict' | 'Full' | 'Invalid' | 'NotSaved' | 'TooOften';

interface Outcome {
    reason?: Reason;
    data?: ArtifactData;
}

/** What the frame hears of a save, with what's saved now. */
type Answer = { data?: ArtifactData } & (
    { saved: number; version?: number } | { refused: number; reason: Reason }
);

type Send = (page: number, saves: Save[]) => Promise<Outcome>;

/** The server takes 120 in a minute, from all open pages of one person. A few may go right after each other. */
const PACE = 500;
const AT_ONCE = 10;
/** What goes in one request. The server says how much there may be in all. */
const MOST_AT_ONCE = 100;
const MOST_CHARS = 300_000;
/** An artifact that never stops saving has a bug. */
const MOST_WAITING = 1000;

/** What to tell whoever looks at it. The artifact itself knows best what to do about the others. */
export const PROBLEMS: Partial<Record<Reason, string>> = {
    Full: 'There’s no room for all that this wants to save, so some of it wasn’t saved.',
    NotSaved: NOT_SAVED,
    TooOften: 'This saves too often, so some of it wasn’t saved.',
};

/**
 * Saves what an artifact asks for, one request after the other, with whatever came meanwhile in the next one.
 * Within a request it's all or nothing, so one that's refused is split until only what's wrong is left out.
 */
export function createSaves(
    page: number,
    tell: (answer: Answer) => void,
    say: (problem?: string) => void,
    send: Send = put,
) {
    const waiting: Save[] = [];
    let isAtIt = false;
    let isLeaving = false;
    let spare = AT_ONCE;
    let last = performance.now();
    let goOn: (() => void) | undefined;

    /** Wait until the next request may go. */
    async function inTime(): Promise<void> {
        const now = performance.now();
        spare = Math.min(AT_ONCE, spare + (now - last) / PACE) - 1;
        last = now;
        const wait = -spare * PACE;

        if (wait > 0 && !isLeaving) {
            await new Promise<void>((resolve) => {
                const timer = setTimeout(resolve, wait);
                goOn = () => {
                    clearTimeout(timer);
                    resolve();
                };
            });
        }
    }

    async function save(saves: Save[]): Promise<void> {
        const { reason, data } = await send(page, saves);

        if (reason && reason !== 'NotSaved' && reason !== 'TooOften' && saves.length > 1) {
            const half = Math.ceil(saves.length / 2);

            await inTime();
            await save(saves.slice(0, half));
            await inTime();
            await save(saves.slice(half));

            return;
        }

        say(reason && PROBLEMS[reason]);
        saves.forEach(({ id, scope, key, value }) => {
            if (reason) {
                tell({ refused: id, reason, data });

                return;
            }

            const now = data?.[scope][key];
            // Someone may have written over it already, and then there's no version to go on from...
            const isStill = data && (now?.value ?? null) === value;

            tell({ saved: id, version: isStill ? (now?.version ?? 0) : undefined, data });
        });
    }

    async function work(): Promise<void> {
        isAtIt = true;

        while (waiting.length > 0) {
            await inTime();
            await save(waiting.splice(0, fitting(waiting)));
        }

        isAtIt = false;
    }

    return {
        add(one: Save): void {
            if (waiting.length >= MOST_WAITING) {
                say(PROBLEMS.TooOften);
                tell({ refused: one.id, reason: 'TooOften' });

                return;
            }

            waiting.push(one);

            if (!isAtIt) {
                void work();
            }
        },
        /** Whoever looked at it goes on, so what's left goes at once. */
        leave(): void {
            isLeaving = true;
            goOn?.();
        },
    };
}

/** How many of these go together: of one part, and each key once. */
function fitting(saves: Save[]): number {
    const [first] = saves;
    const met = new Set<string>();
    let chars = 0;
    const end = saves.findIndex(({ scope, key, value }) => {
        chars += key.length + (value?.length ?? 0);
        const fits =
            scope === first?.scope &&
            !met.has(key) &&
            met.size < MOST_AT_ONCE &&
            (chars <= MOST_CHARS || met.size === 0);
        met.add(key);

        return !fits;
    });

    return end === -1 ? saves.length : end;
}

function put(page: number, saves: Save[]): Promise<Outcome> {
    return new Promise((resolve) => {
        const outcome: Outcome = { reason: 'NotSaved' };

        router.put(
            `/pages/${page}/data`,
            {
                scope: saves[0]?.scope ?? 'mine',
                changes: saves.map(({ key, value, version }) => ({
                    key,
                    value,
                    ...(version !== undefined && { version }),
                })),
            },
            {
                ...inBackground,
                // It's still the same place, and nobody goes back to how it was before...
                preserveUrl: true,
                only: DATA_PROPS,
                onBeforeUpdate: ({ props }) => {
                    const data = props.artifactData as ArtifactData | null | undefined;
                    outcome.data = data?.page === page ? data : undefined;
                },
                onSuccess: () => {
                    outcome.reason = undefined;
                },
                onError: (errors) => {
                    outcome.reason = reasonFor(errors);
                },
                onNetworkError: () => false,
                onHttpException: ({ status }) => {
                    outcome.reason = status === 429 ? 'TooOften' : 'NotSaved';

                    return false;
                },
                onFinish: () => resolve(outcome),
            },
        );
    });
}

/** `refusal` in `artifact_data.rs` names them. */
function reasonFor(errors: Record<string, string>): Reason {
    if ('version' in errors) {
        return 'Conflict';
    }

    return 'full' in errors ? 'Full' : 'Invalid';
}

/** How much there is, for whoever thinks about deleting it. */
export function amountOf(entries: Record<string, Saved>): string {
    const all = Object.entries(entries);

    if (all.length === 0) {
        return 'Nothing yet';
    }

    const bytes = all.reduce(
        (sum, [key, { value }]) => sum + new TextEncoder().encode(key + value).length,
        0,
    );

    return `${all.length} ${all.length === 1 ? 'entry' : 'entries'}, ${fileSize(bytes)}`;
}
