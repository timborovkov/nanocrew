import type { Line } from '@/lib/activity';
import type { Chat } from '@/lib/types';

/**
 * The keys of messages whose writer didn't write the one right above. Only those are named, and keep
 * their distance.
 */
export function firstOfWriter(
    lines: Line[],
    queued: Pick<Chat['queued'][number], 'key' | 'writer'>[],
    headings: ReadonlyMap<string, string>,
): Set<string> {
    const messages = [
        ...lines.map((line) => ({ key: line.key, writer: writerOf(line) })),
        ...queued.map(({ key, writer }) => ({ key, writer })),
    ];

    return new Set(
        messages
            .filter(
                ({ key, writer }, index) =>
                    writer !== undefined &&
                    (index === 0 || messages[index - 1]?.writer !== writer || headings.has(key)),
            )
            .map(({ key }) => key),
    );
}

/** Null for whoever is looking, and undefined for what nobody typed. */
function writerOf(line: Line): string | null | undefined {
    if (line.kind !== 'said' || line.entry.by !== 'user') {
        return undefined;
    }

    const { routine, trigger, writer } = line.entry;

    return routine ||
        trigger === 'recovery' ||
        trigger === 'goal' ||
        trigger === 'meeting' ||
        trigger === 'call'
        ? undefined
        : (writer ?? null);
}
