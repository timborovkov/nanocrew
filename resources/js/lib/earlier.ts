import { usePage } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import { useLiveProp } from '@/lib/feed';
import { jumpTo, messageId } from '@/lib/jump';
import type { Chat, Earlier, Entry } from '@/lib/types';

/** Where to load an earlier part of the chat, as the server wants it. */
type Around = Record<'around', string>;

interface Reach {
    /** What's on the page: the latest part, with an earlier one in its place if there is one. */
    entries: Entry[];
    runs: Chat['runs'];
    pulls: Chat['pulls'];
    /** The entries that some are missing before. */
    gapsBefore: ReadonlySet<string>;
    around?: Around;
    loading: boolean;
    /** Go to a message, wherever it is. */
    jump: (key: string) => void;
}

/** Everything in a chat that's on the page, with a way to messages that aren't yet. */
export function useReach(chat: Chat, latest: Entry[]): Reach {
    const { props } = usePage<{ earlier?: Earlier | null }>();
    const [around, setAround] = useState<Around>();
    const [earlier, setEarlier] = useState(props.earlier);
    const wanted = useRef<string>(undefined);

    // Other visits don't load this prop, so hold on to the last one...
    if (props.earlier !== undefined && props.earlier !== earlier) {
        setEarlier(props.earlier);
    }

    const shown = around ? earlier : undefined;
    const has = new Set(latest.map(({ key }) => key));
    const part = shown?.entries.filter(({ key }) => !has.has(key)) ?? [];
    // What it comes before may have left the page by now, and then all of the page is newer...
    const place = Math.max(
        0,
        latest.findIndex(({ key }) => key === shown?.before),
    );
    const entries = [...latest.slice(0, place), ...part, ...latest.slice(place)];
    const gaps = [
        shown?.gap_before && place > 0 ? part[0]?.key : undefined,
        shown?.gap_after ? latest[place]?.key : undefined,
    ];

    useEffect(() => {
        if (wanted.current && jumpTo(messageId(wanted.current), false)) {
            wanted.current = undefined;
        }
    }, [shown]);

    return {
        entries,
        runs: { ...shown?.runs, ...chat.runs },
        // One run can have parts in both...
        pulls: [
            ...chat.pulls,
            ...(shown?.pulls ?? []).filter(({ id }) => chat.pulls.every((pull) => pull.id !== id)),
        ],
        gapsBefore: new Set(gaps.filter((key) => key !== undefined)),
        around,
        loading:
            around !== undefined &&
            shown !== null &&
            !entries.some(({ key }) => key === around.around),
        jump: (key) => {
            if (!jumpTo(messageId(key))) {
                wanted.current = key;
                setAround({ around: key });
            }
        },
    };
}

/** Loads an earlier part of the chat, and keeps it up to date while it's mounted. */
export function LoadEarlier({ around }: { around: Around }) {
    useLiveProp('earlier', around);

    return null;
}
