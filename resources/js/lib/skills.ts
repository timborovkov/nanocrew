import { reveal } from '@/lib/reveal';
import type { Skill, SkillBefore, SkillContents, SkillSource, ToolUse } from '@/lib/types';

/** How many equal lines stay around a change, so it's clear where it is. */
const AROUND = 2;

/** Comparing takes this much work at most. Past that, everything counts as changed. */
const MOST_PAIRS = 4_000_000;

/** What someone has typed of a skill's name, while the message is nothing but that. */
export function slashQuery(text: string): string | undefined {
    return /^\/(\S*)$/.exec(text)?.[1];
}

/** The text a list was closed at, until something else is typed. Then the same text opens it again. */
export function stillClosedAt(closedAt: string | undefined, text: string): string | undefined {
    return closedAt === text ? closedAt : undefined;
}

/** The names Telegram keeps for itself, as `Command::read` in `src/actions/telegram/commands.rs` has them. */
const TELEGRAM_COMMANDS = ['start', 'switch', 'stop', 'unlink', 'help'];

/** What to know about a skill whose name also does something in Telegram. */
export function telegramNote(name: string): string | undefined {
    const typed = name.trim().replace(/^\/+/, '').toLowerCase();

    return TELEGRAM_COMMANDS.includes(typed)
        ? `In Telegram, /${typed} is a command, so it doesn’t use this skill there.`
        : undefined;
}

/** What fits: the one with exactly that name first, then those that start that way, then the rest. */
export function findChoices<Choice extends { name: string }>(
    choices: Choice[],
    query: string,
): Choice[] {
    const wanted = query.toLowerCase();
    const isExact = ({ name }: Choice) => name === wanted;
    const starts = ({ name }: Choice) => name.startsWith(wanted);

    return [
        ...choices.filter(isExact),
        ...choices.filter((choice) => starts(choice) && !isExact(choice)),
        ...choices.filter((choice) => !starts(choice) && choice.name.includes(wanted)),
    ];
}

/** Which nanos have a skill, in a few words. */
export function whoHas(
    { all_nanos, nano_ids }: Pick<Skill, 'all_nanos' | 'nano_ids'>,
    crew: { id: number; name: string }[],
): string {
    if (all_nanos) {
        return 'All your nanos';
    }

    const chosen = new Set(nano_ids);
    const names = crew.filter(({ id }) => chosen.has(id)).map(({ name }) => name);

    return names.join(', ') || 'No nano';
}

/** Who else gets a change to a skill, to put after its name. */
export function whoElse({ shared, also = [] }: Pick<SkillBefore, 'shared' | 'also'>): string {
    if (shared) {
        return ' for all your nanos';
    }

    return also.length > 0 ? `, also used by ${also.map(reveal).join(', ')}` : '';
}

/** The exact version of a skill on GitHub. */
export function sourceLink({ repository, revision, folder }: SkillSource): string {
    const path = folder.split('/').map(encodeURIComponent).join('/');

    return `https://github.com/${repository}/tree/${revision}/${path}`;
}

/** A page that looks at a link, or at one skill of several behind it. */
export function lookAt(address: string, folder?: string): string {
    const query = new URLSearchParams({ address, ...(folder !== undefined && { folder }) });

    return `/settings/skills/github?${query}`;
}

export interface Change {
    title: string;
    lines: string;
}

/** Everything that's different between two versions of a skill, with hidden characters spelled out. */
export function changesIn(before: SkillContents, after: SkillContents): Change[] {
    const files = (contents: SkillContents) =>
        new Map(contents.files.map(({ path, content }) => [path, content]));
    const [old, now] = [files(before), files(after)];
    const paths = [...new Set([...old.keys(), ...now.keys()])].toSorted();
    const compared = [
        { title: 'When to use it', from: before.description, to: after.description },
        { title: 'Steps', from: before.steps, to: after.steps },
        ...paths.map((path) => ({
            title: fileTitle(path, old.has(path), now.has(path)),
            from: old.get(path),
            to: now.get(path),
        })),
    ];

    return compared
        .filter(({ from, to }) => from !== to)
        .map(({ title, from, to }) => ({ title, lines: changedLines(from ?? '', to ?? '') }));
}

function fileTitle(path: string, was: boolean, is: boolean): string {
    const name = reveal(path);

    return was && is ? name : `${name} (${is ? 'new' : 'deleted'})`;
}

/** The lines that differ, marked with - and +, and a few around them. */
export function changedLines(before: string, after: string): string {
    const lines = compare(split(before), split(after));
    const near = new Set(
        lines.flatMap(({ mark }, at) =>
            mark === ' '
                ? []
                : Array.from({ length: AROUND * 2 + 1 }, (_, step) => at + step - AROUND),
        ),
    );
    const shown: string[] = [];

    if (near.size === 0) {
        return 'Everything stays the same.';
    }

    lines.forEach(({ mark, text }, at) => {
        if (near.has(at)) {
            shown.push(`${mark} ${reveal(text)}`);
        } else if (at === 0 || near.has(at - 1)) {
            shown.push('…');
        }
    });

    return shown.join('\n');
}

interface Line {
    mark: '-' | '+' | ' ';
    text: string;
}

function split(text: string): string[] {
    return text === '' ? [] : text.split('\n');
}

const marked = (mark: Line['mark'], texts: string[]): Line[] =>
    texts.map((text) => ({ mark, text }));

function compare(before: string[], after: string[]): Line[] {
    const shortest = Math.min(before.length, after.length);
    let start = 0;
    let end = 0;

    while (start < shortest && before[start] === after[start]) {
        start += 1;
    }

    while (end < shortest - start && before.at(-1 - end) === after.at(-1 - end)) {
        end += 1;
    }

    return [
        ...marked(' ', before.slice(0, start)),
        ...compareMiddle(
            before.slice(start, before.length - end),
            after.slice(start, after.length - end),
        ),
        ...marked(' ', before.slice(before.length - end)),
    ];
}

/** Keeps the longest run of equal lines there is, and marks the rest. */
function compareMiddle(before: string[], after: string[]): Line[] {
    if (before.length * after.length > MOST_PAIRS) {
        return [...marked('-', before), ...marked('+', after)];
    }

    // How many lines are the same from here to the end, for every pair of places...
    const width = after.length + 1;
    const same = new Uint32Array((before.length + 1) * width);
    const at = (row: number, column: number) => same[row * width + column] ?? 0;

    for (let row = before.length - 1; row >= 0; row -= 1) {
        for (let column = after.length - 1; column >= 0; column -= 1) {
            same[row * width + column] =
                before[row] === after[column]
                    ? at(row + 1, column + 1) + 1
                    : Math.max(at(row + 1, column), at(row, column + 1));
        }
    }

    const lines: Line[] = [];
    let [row, column] = [0, 0];

    while (row < before.length || column < after.length) {
        const [old, now] = [before[row], after[column]];

        if (old !== undefined && old === now) {
            lines.push({ mark: ' ', text: old });
            row += 1;
            column += 1;
        } else if (
            old !== undefined &&
            (now === undefined || at(row + 1, column) >= at(row, column + 1))
        ) {
            lines.push({ mark: '-', text: old });
            row += 1;
        } else {
            lines.push({ mark: '+', text: now ?? '' });
            column += 1;
        }
    }

    return lines;
}

/** One line for loading a skill, which needs no more than that. Undefined for any other tool. */
export function skillNote(use: ToolUse): string | undefined {
    if (use.tool !== 'use_skill') {
        return undefined;
    }

    const name = reveal(typeof use.arguments.name === 'string' ? use.arguments.name : '');

    return use.denied || use.failed ? `Couldn’t load the skill ${name}` : `Used the skill ${name}`;
}
