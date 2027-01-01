import { stricter } from '@/lib/approvals';
import { describeSchedules, moment } from '@/lib/schedules';
import { dateAndTime } from '@/lib/time';
import type {
    ApprovalMode,
    GithubEvent,
    OnBehalf,
    Routine,
    RoutineRun,
    SkippedEvent,
    When,
} from '@/lib/types';

export interface RoutineForm {
    name: string;
    instruction: string;
    when: When[];
    /** One per line, as they're typed. */
    only_when: string[];
    check: string;
    wait_until: string;
    to_telegram: boolean;
}

/** The run a routine is on, or that waits for its turn. */
export function currentRun({ runs }: Routine): RoutineRun | undefined {
    return runs.find(({ status }) => ['queued', 'running', 'waiting'].includes(status));
}

/** Whether something outside Nanocrew can start it. */
export function takesEvents(routine?: Routine): boolean {
    return !!routine && (routine.has_webhook || routine.has_github);
}

/** The line under a routine's name. */
export function summarise(routine: Routine): string {
    if (routine.gave_up) {
        return routine.active
            ? 'Stopped looking after 5 failed runs in a row'
            : 'Paused after 5 failed runs in a row';
    }

    const starts = whatStarts(routine);

    return routine.wait_until && !routine.over
        ? `Waits until ${moment(routine.wait_until)}. ${starts}`
        : starts;
}

function whatStarts(routine: Routine): string {
    const doors = [routine.has_webhook && 'webhook', routine.has_github && 'GitHub']
        .filter(Boolean)
        .join(' or ');

    if (routine.when.length === 0) {
        return doors ? `Started by ${doors}` : 'Only when you start it';
    }

    const when = describeSchedules(routine.when).replaceAll('\n', '; ');

    return doors ? `${when}, or by ${doors}` : when;
}

/** What it's doing now, or else when it will do something again. */
export function whatIsNext(routine: Routine, timezone: string | null): string | undefined {
    const run = currentRun(routine);

    if (run) {
        return RUN_STATES[run.status];
    }

    if (routine.over || !routine.active) {
        return routine.over ? 'Over' : 'Paused';
    }

    return routine.next_run_at ? `Next: ${dateAndTime(routine.next_run_at, timezone)}` : undefined;
}

/** What it means for a routine's runs that nobody checked it. */
export const UNTIL_CHECKED: Record<ApprovalMode, string> = {
    ask: 'Read it before you say yes to what its runs ask for.',
    auto: 'Until you do, it asks you for what Auto would normally allow.',
    never: 'On Never ask, it runs before you’ve read it, so read it soon.',
};

/** When a routine's runs ask. Never less often than those of the nano that asked for it. */
export function runMode(own: ApprovalMode, routine?: Pick<Routine, 'on_behalf'>): ApprovalMode {
    return stricter(own, routine?.on_behalf?.mode ?? own);
}

/** Whether its owner has yet to say that it's what they want. */
export function isUnchecked(routine?: Routine): routine is Routine {
    return !!routine && (routine.unchecked || !!routine.on_behalf);
}

/** What it means for a routine's runs that another nano asked for it, or a mail led to it. */
export function askedFor({ name, mode, by_mail }: Omit<OnBehalf, 'nano_id'>): string {
    const why = by_mail ? 'An email or text message led to this' : `${name} asked for this`;

    switch (mode) {
        case 'ask':
            return `${why}, so its runs ask you before they do something.`;
        case 'auto':
            return `${why}, so a model checks what its runs do.`;
        default:
            return `${why}, so its runs ask you before they use a connection that ${name} can’t.`;
    }
}

/**
 * Whether its mark may be why a run asked for something and never got an answer. Only Auto goes by
 * the mark.
 */
export function asksMore({ unchecked, runs }: Routine, mode: ApprovalMode): boolean {
    return mode === 'auto' && unchecked && runs.some(({ expired }) => expired);
}

export interface NewKey {
    key: string;
    version: number;
}

/** An address where something outside Nanocrew can start a routine. */
export interface Door {
    id: string | null;
    /** How many keys it has had. */
    version: number;
    hasKey: boolean;
}

/** The key that was just made, unless another tab has made a newer one or removed the address. */
export function newKey(door: Door, made: NewKey | null): string | undefined {
    return door.id !== null && made && made.version >= door.version ? made.key : undefined;
}

/** Why its webhook turns every call down, if it does. */
export function whyRefused({ active, gave_up }: Routine, archived: boolean): string | undefined {
    if (archived) {
        return 'This nano is archived, so calls are refused until you restore it.';
    }

    if (active && gave_up) {
        return 'It stopped after 5 failed runs in a row, so calls are refused until a run works again.';
    }

    return active
        ? undefined
        : 'This routine is paused, so calls are refused until you turn it on.';
}

/** Only what was changed, so saving never puts back an old copy of the rest. */
export function changes(before: RoutineForm, after: RoutineForm): Partial<RoutineForm> {
    const changed: Partial<RoutineForm> = {};

    if (after.name !== before.name) {
        changed.name = after.name;
    }

    if (after.instruction !== before.instruction) {
        changed.instruction = after.instruction;
    }

    if (JSON.stringify(after.when) !== JSON.stringify(before.when)) {
        changed.when = after.when;
    }

    // Someone who types leaves empty lines behind...
    const words = after.only_when.filter((word) => word.trim() !== '');

    if (JSON.stringify(words) !== JSON.stringify(before.only_when)) {
        changed.only_when = words;
    }

    if (after.check.trim() !== before.check) {
        changed.check = after.check;
    }

    if (after.wait_until !== before.wait_until) {
        changed.wait_until = after.wait_until;
    }

    if (after.to_telegram !== before.to_telegram) {
        changed.to_telegram = after.to_telegram;
    }

    return changed;
}

export const RUN_STATES: Record<RoutineRun['status'], string> = {
    queued: 'Waiting for its turn',
    running: 'Running',
    waiting: 'Needs your OK',
    completed: 'Done',
    failed: 'Failed',
    stopped: 'Stopped',
};

/** How a run went, in a few words. */
export function howItWent({
    status,
    reached_limit: atLimit,
    quiet,
    skipped,
}: Pick<RoutineRun, 'status' | 'reached_limit' | 'quiet' | 'skipped'>): string {
    if (atLimit && status === 'completed') {
        return 'Got stuck';
    }

    if (skipped && status === 'completed') {
        return 'Skipped, nothing new';
    }

    return quiet ? 'Nothing to report' : RUN_STATES[status];
}

/** Why an event didn't start a routine. */
export const SKIPPED: Record<SkippedEvent['reason'], string> = {
    words: 'Has none of its words',
    event: 'Not an event it uses',
    full: 'Too many were waiting',
    often: 'Too many in a minute',
};

export const GITHUB_EVENTS: { event: GithubEvent; label: string }[] = [
    { event: 'push', label: 'Pushes' },
    { event: 'issues', label: 'Issues' },
    { event: 'pull_request', label: 'Pull requests' },
    { event: 'pull_request_review', label: 'Reviews' },
    { event: 'pull_request_review_comment', label: 'Comments on code' },
    { event: 'issue_comment', label: 'Comments on issues and pull requests' },
    { event: 'workflow_run', label: 'Finished workflows' },
];

/** GitHub's name for something that happened there, as words. */
export function onGithub(event: string): string {
    return `GitHub ${event.replaceAll('_', ' ').replace(/s$/, '')}`;
}

/** The chosen ones, as someone reads them. */
export function listEvents(chosen: GithubEvent[]): string {
    const events = new Set(chosen);

    return GITHUB_EVENTS.filter(({ event }) => events.has(event))
        .map(({ label }) => label.toLowerCase())
        .join(', ');
}
