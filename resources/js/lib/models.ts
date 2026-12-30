import type { Effort, ModelGroup, Nano, SharedProps } from '@/lib/types';

/** How many models to show for each connection. Searching finds the rest. */
const SHOWN = 50;

/** One row in the model picker. Without a connection, it's the default. */
export interface Option {
    key: string;
    label: string;
    detail: string | null;
    connectionId: number | null;
    model: string | null;
}

export interface Section {
    value: string;
    label: string | null;
    more: number;
    items: Option[];
}

export function optionKey(connectionId: number | null, model: string | null): string {
    if (connectionId === null) {
        return model === null ? 'default' : `server:${model}`;
    }

    return `${connectionId}:${model}`;
}

/** The picker's rows for a search. An ID nobody listed can still be used with any connection. */
export function sections(
    groups: ModelGroup[],
    fallback: string,
    query: string,
    server: string | null = null,
): Section[] {
    const typed = query.trim();
    const words = typed.toLowerCase().split(/\s+/);

    const listed = groups.map(({ connection_id, label, models }) => {
        const matches = models.filter(({ id, name }) => {
            const text = `${id} ${name}`.toLowerCase();

            return words.every((word) => text.includes(word));
        });
        const items: Option[] = matches.slice(0, SHOWN).map(({ id, name }) => ({
            key: optionKey(connection_id, id),
            label: name,
            detail: name === id ? null : id,
            connectionId: connection_id,
            model: id,
        }));

        if (isModelId(typed) && !models.some(({ id }) => id === typed)) {
            items.push({
                key: optionKey(connection_id, typed),
                label: `Use “${typed}”`,
                detail: null,
                connectionId: connection_id,
                model: typed,
            });
        }

        return {
            value: String(connection_id),
            label,
            more: Math.max(0, matches.length - SHOWN),
            items,
        };
    });

    const first: Section = {
        value: 'default',
        label: null,
        more: 0,
        items: [{ key: 'default', label: fallback, detail: null, connectionId: null, model: null }],
    };

    if (server) {
        first.items.push({
            key: optionKey(null, server),
            label: server,
            detail: 'This server’s model',
            connectionId: null,
            model: server,
        });
    }

    return [...(typed ? [] : [first]), ...listed.filter(({ items }) => items.length > 0)];
}

function isModelId(text: string): boolean {
    return text.length > 0 && text.length <= 200 && !/\s/.test(text);
}

/** Whether there's any model to think with: the nano's own, someone's main one, or the server's. */
export function hasModel(mainModel: SharedProps['mainModel'], nano?: Nano): boolean {
    return Boolean(mainModel?.name ?? nano?.model_name);
}

export const EFFORTS: readonly { value: Effort; label: string }[] = [
    { value: 'low', label: 'Low' },
    { value: 'medium', label: 'Medium' },
    { value: 'high', label: 'High' },
];

export const MODELS_CHOICE = 'The model’s own default';

/** What a nano without its own effort goes by. */
export function effortOfAll(mainModel: SharedProps['mainModel']): string {
    const chosen = EFFORTS.find(({ value }) => value === mainModel?.effort);

    return `Same as my account (${chosen?.label ?? MODELS_CHOICE})`;
}

export const AUTOMATIC = 'automatic';

/** When long chats are summed up. */
export interface Summaries {
    /** In percent of what the model can read. Empty means automatic. */
    at: number | null;
    /** About how many tokens each choice comes to with their main model. */
    points: { at: number | null; tokens: number }[];
}

export function summaryChoices({ points }: Summaries) {
    return points.map(({ at }) =>
        at === null
            ? { value: AUTOMATIC, label: 'Automatic' }
            : { value: String(at), label: `${at}% of what the model can read` },
    );
}

export function summaryHint({ at, points }: Summaries): string {
    const tokens = points.find((point) => point.at === at)?.tokens ?? 0;
    const thousands = Math.round(tokens / 1_000);

    return `With your main model, that’s at about ${thousands}k tokens. Later remembers more, but each step costs more.`;
}
