import { HttpResponseError } from '@inertiajs/core';

import type { GithubEvent, When } from '@/lib/types';
import { listEvents } from '@/lib/routines';
import { describeSchedules } from '@/lib/schedules';

/** The server has the same limits, in `imports.rs`. */
const MAX_FILES = 20;
const MAX_BYTES = 10 * 1024 * 1024;
const MAX_REQUEST_BYTES = 20 * 1024 * 1024;

/** How much one nano can remember. */
export const MAX_MEMORY = 16_000;

const MIN_MEMBERS = 2;
const MAX_MEMBERS = 10;

/** The app an import is from. */
export type Source = 'grok_bot' | 'openclaw' | 'hermes' | 'assistant';

export const SOURCES: { value: Source; label: string }[] = [
    { value: 'grok_bot', label: 'Grok Bot' },
    { value: 'openclaw', label: 'OpenClaw' },
    { value: 'hermes', label: 'Hermes' },
    { value: 'assistant', label: 'ChatGPT, Claude or another assistant' },
];

export interface NewMemory {
    id: string;
    text: string;
}

export interface NewSkill {
    id: string;
    name: string;
    description: string;
    steps: string;
}

export interface NewRoutine {
    id: string;
    name: string;
    instruction: string;
    when: When[];
    webhook: boolean;
    github: GithubEvent[];
    skills: string[];
    to_do: string[];
}

export interface NewBot {
    id: string;
    name: string;
    role: string;
    job: string;
    memories: NewMemory[];
    skills: NewSkill[];
    routines: NewRoutine[];
    to_do: string[];
    left_out: string[];
    /** Where something looked like a key or a password. */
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
    /** Where something looked like a key or a password, outside of the bots. */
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
        return 'The connection broke, so some of this may be there already. Import again to finish. Nothing is made twice.';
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

export function partsOf({ memories, skills, routines }: NewBot): string[] {
    return [...memories, ...skills, ...routines].map(({ id }) => id);
}

/** What's ticked to begin with: everything but bots that are here already. */
export function chooseAll({ bots, groups, already }: ImportPreview): Chosen {
    const isHere = new Set(already);

    return new Set([
        ...bots.filter(({ id }) => !isHere.has(id)).map(({ id }) => id),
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

/** What will start a routine once it's on. */
export function startedBy({ when, webhook, github }: NewRoutine): string {
    if (webhook) {
        return 'Started by a webhook';
    }

    if (github.length > 0) {
        return `Started by GitHub: ${listEvents(github)}`;
    }

    return when.length > 0
        ? describeSchedules(when).replaceAll('\n', '; ')
        : 'Nothing starts it by itself yet';
}

/** Everything that's left to do, to paste somewhere else. */
export function toDoText({ nanos }: Outcome): string {
    return nanos
        .filter(({ to_do }) => to_do.length > 0)
        .map(({ name, to_do }) => [name, ...to_do.map((task) => `- ${task}`)].join('\n'))
        .join('\n\n');
}
