import { reveal } from '@/lib/reveal';
import { changedLines } from '@/lib/skills';
import type { NanoChange, ToolUse } from '@/lib/types';

/** What a nano did to another one, in the past tense for a line and as a request for a card. */
const DEEDS: Record<string, { did: string; wants: string }> = {
    create_nano: { did: 'Made', wants: 'Make a nano:' },
    change_nano: { did: 'Changed', wants: 'Change' },
    set_nano_aside: { did: 'Archived', wants: 'Archive' },
    bring_back_nano: { did: 'Restored', wants: 'Restore' },
    stop_nano: { did: 'Stopped', wants: 'Stop' },
};

const PARTS: Record<NanoChange['parts'][number]['what'], string> = {
    name: 'Name',
    role: 'Role',
    instructions: 'Instructions',
    introduction: 'How other nanos see it',
    color: 'Color',
    picture: 'Picture',
    model: 'Model',
};

export interface NanoDeed {
    /** The nano it was done to. */
    id: number;
    text: string;
}

/** Whether a tool makes another nano, or does something to one. */
export function managesNanos(tool: string): boolean {
    return tool in DEEDS;
}

/** What a call did to another nano, once it's done. */
export function nanoDeed(use: ToolUse): NanoDeed | undefined {
    const deed = DEEDS[use.tool];
    const value = use.output?.value;

    if (!deed || use.failed || use.denied || !value || typeof value !== 'object') {
        return undefined;
    }

    const { nano, name } = value as Record<string, unknown>;

    return typeof nano === 'number' && typeof name === 'string'
        ? { id: nano, text: `${deed.did} ${reveal(name)}` }
        : undefined;
}

/** What a call would do, in a few words. The server knows the name, because the call only has an id. */
export function wantsWith(tool: string, change?: NanoChange | null): string {
    const wants = DEEDS[tool]?.wants ?? '';

    return change ? `${wants} ${reveal(change.name)}` : `${wants.replace(/ a nano:$/, '')} a nano`;
}

/** Everything that would change, with what it says now, for whoever decides about it. */
export function changesTo({ nano, parts }: NanoChange): string {
    return parts
        .filter(({ what }) => nano !== null || what !== 'name')
        .map(({ what, before, after }) => {
            const now = before ?? '';
            const text = now ? changedLines(now, after) : reveal(after);

            return text.includes('\n') || now
                ? `${PARTS[what]}:\n${text.replace(/^/gm, '    ')}`
                : `${PARTS[what]}: ${text}`;
        })
        .join('\n');
}
