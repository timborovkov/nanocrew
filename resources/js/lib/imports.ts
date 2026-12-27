import { HttpResponseError } from '@inertiajs/core';

import type { GithubEvent, Look, When } from '@/lib/types';
import { reveal } from '@/lib/reveal';
import { listEvents } from '@/lib/routines';
import { describeSchedules } from '@/lib/schedules';

/** The server has the same limits, in `imports.rs`. */
const MAX_FILES = 20;
const MAX_BYTES = 10 * 1024 * 1024;
const MAX_REQUEST_BYTES = 20 * 1024 * 1024;

/** How much one nano can remember. */
export const MAX_MEMORY = 16_000;

/** How much of a bot's instructions shows by itself. The server counts the same way. */
const SHOWN_CHARS = 600;
const SHOWN_LINES = 12;

const MIN_MEMBERS = 2;
const MAX_MEMBERS = 10;

/** The app an import is from. */
export type Source = 'nanocrew' | 'grok_bot' | 'openclaw' | 'hermes' | 'assistant';

export const SOURCES: { value: Source; label: string }[] = [
    { value: 'grok_bot', label: 'Grok Bot' },
    { value: 'openclaw', label: 'OpenClaw' },
    { value: 'hermes', label: 'Hermes' },
    { value: 'nanocrew', label: 'Another Nanocrew' },
    { value: 'assistant', label: 'ChatGPT, Claude or another assistant' },
];

interface NewMemory {
    id: string;
    text: string;
}

interface NewSkill {
    id: string;
    name: string;
    description: string;
    steps: string;
    to_do: string[];
}

export interface NewRoutine {
    id: string;
    name: string;
    instruction: string;
    when: When[];
    webhook: boolean;
    github: GithubEvent[];
    /** What an event has to hold one of. */
    only_when: string[];
    skills: string[];
    to_do: string[];
}

export interface NewBot {
    id: string;
    name: string;
    role: string;
    /** What other nanos hear about it. */
    introduction: string;
    job: string;
    /** Only a nano from another Nanocrew brings one. */
    look: Look | null;
    memories: NewMemory[];
    skills: NewSkill[];
    routines: NewRoutine[];
    to_do: string[];
    left_out: string[];
    /** What looked like a key or a password, and where. */
    secrets: string[];
}

export interface NewGroup {
    id: string;
    name: string;
    members: string[];
    /** How many of its members aren't in the import. */
    missing: number;
}

/** What some files come to, before anything is made of them. */
export interface ImportPreview {
    bots: NewBot[];
    groups: NewGroup[];
    skipped: { name: string; reason: string }[];
    had_hidden: boolean;
    /** What looked like a key or a password, and where, outside of the bots. */
    secrets: string[];
    /** The bots that seem to be here already. */
    already: string[];
    seen: string;
    key: string;
}

export interface Made {
    /** Its ID in the import. */
    key: string;
    name: string;
    id: number | null;
    problem: string | null;
    to_do: string[];
}

export interface Outcome {
    nanos: Made[];
    groups: Made[];
}

/** The IDs of what comes over. */
export type Chosen = ReadonlySet<string>;

/** Why some files can't be sent, if they can't. */
export function refuseFiles(files: { size: number }[]): string | undefined {
    if (files.length > MAX_FILES) {
        return `Choose up to ${MAX_FILES} files at a time, or one .zip with all of them.`;
    }

    if (files.some(({ size }) => size > MAX_BYTES)) {
        return 'Each file can be up to 10 MB.';
    }

    return files.reduce((sum, { size }) => sum + size, 0) > MAX_REQUEST_BYTES
        ? 'All files together can be up to 20 MB.'
        : undefined;
}

/** Why files couldn't be read. A refusal says so itself. */
export function explainUnread(error: unknown): string | undefined {
    if (!(error instanceof HttpResponseError)) {
        return 'The connection broke. Try again.';
    }

    switch (error.response.status) {
        case 422:
            return undefined;
        case 429:
            return 'That was a lot at once. Wait a minute and try again.';
        default:
            return 'Something went wrong on the server. Try again.';
    }
}

/** Why nothing came back from an import. A refusal says so itself. */
export function explainFailure(error: unknown): string | undefined {
    if (!(error instanceof HttpResponseError)) {
        return 'The connection broke, so some of this may be there already. Import again to finish, which makes nothing twice. If that doesn’t work, start over and choose the file again.';
    }

    switch (error.response.status) {
        case 422:
            return undefined;
        case 404:
            return 'You can’t use this space any more.';
        case 429:
            return 'That was a lot at once. Wait a minute and try again.';
        default:
            return 'Something went wrong on the server, so some of this may be there already. Import again to finish. Nothing is made twice.';
    }
}

function partsOf({ memories, skills, routines }: NewBot): string[] {
    return [...memories, ...skills, ...routines].map(({ id }) => id);
}

/** The start of some instructions, if all of them would be too long to show without being asked. */
export function startOf(job: string): string | undefined {
    const characters = [...job];
    const lines = job.split('\n');

    if (characters.length <= SHOWN_CHARS && lines.length <= SHOWN_LINES) {
        return undefined;
    }

    return [...lines.slice(0, SHOWN_LINES).join('\n')].slice(0, SHOWN_CHARS).join('').trimEnd();
}

/** The bots whose instructions show in full by themselves. Only a bot whose owner saw them can come over. */
export function readAlready({ bots }: ImportPreview): Chosen {
    return new Set(bots.filter(({ job }) => startOf(job) === undefined).map(({ id }) => id));
}

/** What's ticked to begin with: everything but bots that are here already, or still have to be read. */
export function chooseAll(preview: ImportPreview): Chosen {
    const { bots, groups, already } = preview;
    const isHere = new Set(already);
    const isRead = readAlready(preview);

    return new Set([
        ...bots.filter(({ id }) => !isHere.has(id) && isRead.has(id)).map(({ id }) => id),
        ...bots.flatMap(partsOf),
        ...groups.map(({ id }) => id),
    ]);
}

export function choose(chosen: Chosen, ids: string[], isChosen: boolean): Chosen {
    const next = new Set(chosen);

    for (const id of ids) {
        if (isChosen) {
            next.add(id);
        } else {
            next.delete(id);
        }
    }

    return next;
}

/** Why a group can't be made with what's ticked now, if it can't. */
export function whyNoGroup({ members }: NewGroup, chosen: Chosen): string | undefined {
    if (members.length < MIN_MEMBERS) {
        return `It has fewer than ${MIN_MEMBERS} bots in this import.`;
    }

    if (members.length > MAX_MEMBERS) {
        return `A group can have up to ${MAX_MEMBERS} nanos.`;
    }

    return members.every((id) => chosen.has(id)) ? undefined : 'Tick all of its bots first.';
}

/** What to ask for: only what's ticked in a bot that is ticked too. */
export function listChosen({ bots, groups }: ImportPreview, chosen: Chosen): string {
    const parts = bots
        .filter(({ id }) => chosen.has(id))
        .flatMap((bot) => [bot.id, ...partsOf(bot)]);
    const whole = groups.filter((group) => !whyNoGroup(group, chosen)).map(({ id }) => id);

    return [...parts, ...whole].filter((id) => chosen.has(id)).join(',');
}

/** How much of a bot's memory is ticked, in characters as the server counts them. */
export function memorySize({ memories }: NewBot, chosen: Chosen): number {
    return memories
        .filter(({ id }) => chosen.has(id))
        .reduce((sum, { text }) => sum + [...text].length, 0);
}

export function count(number: number, one: string, many: string): string {
    return `${number.toLocaleString('en')} ${number === 1 ? one : many}`;
}

/** The line under a bot's name. */
export function whatItHas({ memories, skills, routines }: NewBot): string {
    const parts = [
        memories.length > 0 && count(memories.length, 'memory', 'memories'),
        skills.length > 0 && count(skills.length, 'skill', 'skills'),
        routines.length > 0 && count(routines.length, 'routine', 'routines'),
    ].filter(Boolean);

    return parts.length > 0 ? parts.join(', ') : 'Only its instructions';
}

/** Everything that will start a routine once it's on. */
export function startedBy({ when, webhook, github, only_when: words }: NewRoutine): string {
    const starts = [
        when.length > 0 && describeSchedules(when).replaceAll('\n', '; '),
        webhook && 'Started by a webhook',
        github.length > 0 && `Started by GitHub: ${listEvents(github)}`,
        words.length > 0 && `Only when an event contains: ${reveal(words.join(', '))}`,
    ].filter(Boolean);

    return starts.length > 0 ? starts.join('; ') : 'Nothing starts it by itself yet';
}

/** Everything that's left to do, to paste somewhere else. */
export function toDoText({ nanos }: Outcome): string {
    return nanos
        .filter(({ to_do }) => to_do.length > 0)
        .map(({ name, to_do }) => [name, ...to_do.map((task) => `- ${task}`)].join('\n'))
        .join('\n\n');
}
