import type { DraftAdded, FeedEvent } from '@/lib/types';

type DraftEvent = Extract<FeedEvent, { type: 'draft' }>;

const keyOf = (event: DraftEvent | DraftAdded) =>
    [event.nano_id, event.group_id, event.side_chat_id, event.subagent_id].join('/');

/**
 * Makes whole drafts of what the server adds to them. It sends each only once in full, and a tab that joins
 * later needs all of it.
 */
export function createDrafts() {
    const drafts = new Map<string, DraftEvent>();

    return {
        /** An event as pages get it, or nothing if it adds to a draft that never came. */
        read: (data: string): string | undefined => {
            // The others go on without being read...
            if (data.startsWith('{"type":"connected"')) {
                drafts.clear();
            }

            if (!data.startsWith('{"type":"draft')) {
                return data;
            }

            const event = JSON.parse(data) as DraftEvent | DraftAdded;

            if (event.type === 'draft') {
                drafts.set(keyOf(event), event);

                return data;
            }

            const before = drafts.get(keyOf(event));

            if (before?.draft.version !== event.after) {
                return undefined;
            }

            const tools = [...before.draft.tools];
            event.tools.forEach(([place, tool]) => (tools[place] = tool));

            const { version } = event;
            const text = before.draft.text + event.text;
            const whole = { ...before, draft: { ...before.draft, version, text, tools } };
            drafts.set(keyOf(event), whole);

            return JSON.stringify(whole);
        },
    };
}
