import { usePage } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import { useLiveProp } from '@/lib/feed';
import { jumpTo, messageId } from '@/lib/jump';
import type { Chat, Earlier, Entry } from '@/lib/types';

/** Where to load an earlier part of the chat, as the server wants it. */
export type Around = Record<'around', string>;

interface Reach {
    /** What's on the page: the earlier part if there is one, then the rest. */
    entries: Entry[];
    runs: Chat['runs'];
    /** The entry that some are missing before. */
    gapBefore?: string;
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
    const before = shown?.entries.filter(({ key }) => !has.has(key)) ?? [];

    useEffect(() => {
        if (wanted.current && jumpTo(messageId(wanted.current), false)) {
            wanted.current = undefined;
        }
    }, [shown]);

    return {
        entries: [...before, ...latest],
        runs: { ...shown?.runs, ...chat.runs },
        gapBefore: shown?.gap ? latest[0]?.key : undefined,
        around,
        loading:
            around !== undefined &&
            shown !== null &&
            ![...before, ...latest].some(({ key }) => key === around.around),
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
