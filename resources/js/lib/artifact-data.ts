import { router } from '@inertiajs/react';

import { fileSize } from '@/lib/files';
import type { GuestRole } from '@/lib/guests';
import { inBackground, NOT_SAVED } from '@/lib/saves';
import { reloadUnsaved } from '@/lib/unsaved';

interface Saved {
    /** JSON. */
    value: string;
    version: number;
}

/** What an HTML artifact remembers, as whoever looks at it may see it. */
export interface ArtifactData {
    /** Which artifact it's of. */
    page: number;
    /** What everyone who has it shares. */
    shared: Record<string, Saved>;
    /** What's only theirs. */
    mine: Record<string, Saved>;
    /** When the server read it, in milliseconds. */
    as_of: number;
}

/** Someone who has an artifact open. */
export interface Me {
    name: string;
    role: 'member' | GuestRole;
}

/** What a frame gets to work with. */
export interface Memory {
    page: number;
    /** Which version runs. */
    /** Which version it is, which a guest doesn't hear. */
    revision?: number;
    data?: ArtifactData;
    /** Not in an older version, which may not know what a newer one saved. */
    canSave: boolean;
    /** Who looks at it, which the artifact gets to know. */
    me: Me;
    /** What the nano is called that it may write to, if there's one that can answer. */
    writesTo?: string;
    /** For a guest: something the artifact put together went to the nano. */
    onSent?: () => void;
}

/** What an open page loads again when an artifact saved something, or something went wrong in it. */
export const DATA_PROPS = ['artifactData', 'artifactProblems'];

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
    /** Whether the artifact goes on as if it were saved, and never asks for it again. */
    isKept?: boolean;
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

/** How to reach the server, and how long to wait before trying again. Tests have their own. */
interface Ways {
    send?: (page: number, saves: Save[]) => Promise<Outcome>;
    load?: (page: number) => Promise<ArtifactData | undefined>;
    wait?: number;
}

/**
 * The server takes 120 in a minute, from all open pages of one person. A few may go right after each other, and
 * with those it's still fewer.
 */
const PACE = 600;
const AT_ONCE = 10;
/** With several pages open it can be too many all the same. A minute of trying again gets past that. */
const WAIT = 10_000;
const LONGEST_WAIT = 60_000;
const MOST_TRIES = 8;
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

/** What waits to be saved, with every save that this one answers. */
interface Waiting extends Save {
    ids: number[];
}

type Saves = ReturnType<typeof createSaves>;

/** All that may still save something, also for what was closed. */
const running = new Set<Saves>();

/**
 * Saves what an artifact asks for, one request after the other, with whatever came meanwhile in the next one.
 * Within a request it's all or nothing, so one that's refused is split until only what's wrong is left out.
 */
export function createSaves(
    page: number,
    tell: (answer: Answer) => void,
    say: (problem?: string) => void,
    { send = put, load = read, wait = WAIT }: Ways = {},
) {
    const waiting: Waiting[] = [];
    /** What isn't saved, by its part and key. */
    const problems = new Map<string, { text: string; isKept?: boolean }>();
    /** The parts that were deleted, so nothing for them goes any more. */
    const gone = new Set<Save['scope']>();
    /** What failed since the last rest. Everything else gets its turn before those are tried again. */
    const tried = new Set<Waiting>();
    let isAtIt = false;
    let isLeaving = false;
    let isResting = false;
    let hasSaved = false;
    let spare = AT_ONCE;
    let last = performance.now();
    let goOn: (() => void) | undefined;
    let held: PromiseWithResolvers<void> | undefined;
    let sending: Promise<unknown> = Promise.resolve();

    /** Wait, unless whoever looks at it goes on. */
    async function pause(time: number): Promise<void> {
        if (time > 0 && !isLeaving) {
            await new Promise<void>((resolve) => {
                const timer = setTimeout(resolve, time);
                goOn = () => {
                    clearTimeout(timer);
                    resolve();
                };
            });
        }
    }

    /** Wait until the next request may go. */
    async function inTime(): Promise<void> {
        const now = performance.now();
        spare = Math.min(AT_ONCE, spare + (now - last) / PACE) - 1;
        last = now;
        await pause(-spare * PACE);
    }

    /** Nothing if what it's for was deleted meanwhile. */
    async function attempt(saves: Waiting[]): Promise<Outcome | undefined> {
        for (let tries = 1; ; tries += 1) {
            await held?.promise;

            if (saves.some(({ scope }) => gone.has(scope))) {
                return undefined;
            }

            const request = send(page, saves);
            sending = request;
            const outcome = await request;

            if (outcome.reason !== 'TooOften' || tries === MOST_TRIES) {
                return outcome;
            }

            // Also if they go on, because it would only be refused again...
            await new Promise((resolve) => setTimeout(resolve, wait));
        }
    }

    function note({ scope, key, isKept }: Save, reason?: Reason): void {
        const text = reason && PROBLEMS[reason];

        if (text) {
            problems.set(`${scope} ${key}`, { text, isKept });
        } else {
            problems.delete(`${scope} ${key}`);
        }
    }

    const sayWhatIsLeft = () => say([...problems.values()].at(-1)?.text);

    /** Returns what to try again. */
    async function save(saves: Waiting[]): Promise<Waiting[]> {
        const outcome = await attempt(saves);

        if (!outcome) {
            return [];
        }

        const { reason } = outcome;

        if (reason && reason !== 'NotSaved' && reason !== 'TooOften' && saves.length > 1) {
            const half = Math.ceil(saves.length / 2);

            await inTime();
            const again = await save(saves.slice(0, half));
            await inTime();

            return [...again, ...(await save(saves.slice(half)))];
        }

        // A refusal comes without what's there now, and trying again needs that...
        const data = reason === 'Conflict' ? await load(page) : outcome.data;
        hasSaved ||= !reason;

        return saves.filter((one) => {
            const { scope, key, value, ids } = one;
            note(one, reason);

            // The artifact shows this as if it were saved, and nobody else will try again...
            if (reason === 'NotSaved' && one.isKept && !isLeaving) {
                return true;
            }

            const now = data?.[scope][key];
            // Someone may have written over it already, and then there's no version to go on from...
            const isStill = data && (now?.value ?? null) === value;
            const version = isStill ? (now?.version ?? 0) : undefined;

            ids.forEach((id) =>
                tell(reason ? { refused: id, reason, data } : { saved: id, version, data }),
            );

            return false;
        });
    }

    function putBack(one: Waiting): void {
        const newer = waiting.find(({ scope, key }) => scope === one.scope && key === one.key);

        if (newer) {
            newer.ids.unshift(...one.ids);
        } else {
            waiting.push(one);
        }
    }

    async function work(): Promise<void> {
        let failures = 0;
        isAtIt = true;

        while (waiting.length > 0) {
            await inTime();
            // The artifact heard of these and did what it wanted about them...
            const passing = [...problems].filter(([, { isKept }]) => !isKept);
            hasSaved = false;
            const again = await save(waiting.splice(0, fitting(waiting)));

            if (hasSaved) {
                passing
                    .filter(([name, problem]) => problems.get(name) === problem)
                    .forEach(([name]) => problems.delete(name));
            }

            sayWhatIsLeft();
            again.forEach((one) => {
                putBack(one);
                tried.add(one);
            });

            if (again.length === 0) {
                failures = 0;
            }

            if (waiting.length > 0 && waiting.every((one) => tried.has(one))) {
                tried.clear();
                failures += 1;
                isResting = true;
                await pause(Math.min(LONGEST_WAIT, wait * 2 ** (failures - 1)));
                isResting = false;
            }
        }

        isAtIt = false;
        endIfDone();
    }

    function endIfDone(): void {
        if (isLeaving && !isAtIt) {
            running.delete(saves);
        }
    }

    const saves = {
        page,
        add(one: Save): void {
            if (gone.has(one.scope)) {
                tell({ refused: one.id, reason: 'NotSaved' });

                return;
            }

            // Of someone's own things only the newest counts, so it takes the place of one that didn't go yet...
            const older = waiting.find(
                ({ scope, key }) => scope === 'mine' && scope === one.scope && key === one.key,
            );

            if (older) {
                Object.assign(older, one, { ids: [...older.ids, one.id] });
                tried.delete(older);
            } else if (waiting.length >= MOST_WAITING) {
                note(one, 'TooOften');
                sayWhatIsLeft();
                tell({ refused: one.id, reason: 'TooOften' });
            } else {
                waiting.push({ ...one, ids: [one.id] });
            }

            if (!isAtIt) {
                void work();
            } else if (isResting) {
                goOn?.();
            }
        },
        /** Whoever looked at it goes on, so what's left goes at once. */
        leave(): void {
            isLeaving = true;
            goOn?.();
            endIfDone();
        },
        /** Send nothing more until `release`. Returns once nothing is on its way. */
        async hold(): Promise<void> {
            held ??= Promise.withResolvers();
            await sending;
        },
        release(): void {
            held?.resolve();
            held = undefined;
        },
        /** A part was deleted, so what still waits for it goes too. */
        forget(scope: Save['scope']): void {
            gone.add(scope);
            [...problems.keys()]
                .filter((name) => name.startsWith(`${scope} `))
                .forEach((name) => problems.delete(name));
            sayWhatIsLeft();
        },
    };

    running.add(saves);

    return saves;
}

/** Let nothing of an artifact be saved while something of it is deleted, or it would come back. */
export async function holdSaves(page: number) {
    const all = [...running].filter((saves) => saves.page === page);
    await Promise.all(all.map((saves) => saves.hold()));

    return {
        forget: (scope: Save['scope']) => all.forEach((saves) => saves.forget(scope)),
        release: () => all.forEach((saves) => saves.release()),
    };
}

/** How many of these go together: of one part, and each key once. */
function fitting(saves: readonly Save[]): number {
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

/** The same for a guest, who has an address of their own. */
export function putAsGuest(page: number, saves: Save[]): Promise<Outcome> {
    return put(page, saves, `/guest/${page}/data`);
}

function put(page: number, saves: Save[], address = `/pages/${page}/data`): Promise<Outcome> {
    return new Promise((resolve) => {
        const outcome: Outcome = { reason: 'NotSaved' };

        router.put(
            address,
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

/** What's there now, for the page and for whoever has to go on from it. */
function read(page: number): Promise<ArtifactData | undefined> {
    return new Promise((resolve) => {
        let data: ArtifactData | null | undefined;

        reloadUnsaved({
            only: DATA_PROPS,
            onBeforeUpdate: ({ props }) => {
                data = props.artifactData as ArtifactData | null | undefined;
            },
            onNetworkError: () => false,
            onHttpException: () => false,
            onFinish: () => resolve(data?.page === page ? data : undefined),
        });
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
