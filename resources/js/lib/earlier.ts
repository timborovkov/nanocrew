import { usePage } from '@inertiajs/react';
import { useEffect, useEffectEvent, useRef, useState } from 'react';

import { useLiveProp } from '@/lib/feed';
import { jumpTo, messageId } from '@/lib/jump';
import type { Chat, Earlier, Entry, Exchange } from '@/lib/types';

/** Where to load an earlier part of the chat, as the server wants it. */
type Around = Record<'around', string>;

/** The latest part of a chat, with a nano or in a group. */
type Latest = Pick<Chat, 'runs' | 'pulls' | 'teamwork'>;

interface Reach<One extends Entry> {
    /** What's on the page: the latest part, with an earlier one in its place if there is one. */
    entries: One[];
    runs: Chat['runs'];
    pulls: Chat['pulls'];
    exchanges: Exchange[];
    /** The entries that some are missing before. */
    gapsBefore: ReadonlySet<string>;
    around?: Around;
    loading: boolean;
    /** Go to a message, wherever it is. */
    jump: (key: string, smoothly?: boolean) => void;
}

/** Everything in a chat that's on the page, with a way to messages that aren't yet. */
export function useReach<One extends Entry>(chat: Latest, latest: One[]): Reach<One> {
    const { props } = usePage<{ earlier?: Earlier<One> | null }>();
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
        pulls: both(chat.pulls, shown?.pulls),
        exchanges: both(chat.teamwork.exchanges, shown?.exchanges),
        gapsBefore: new Set(gaps.filter((key) => key !== undefined)),
        around,
        loading:
            around !== undefined &&
            shown !== null &&
            !entries.some(({ key }) => key === around.around),
        jump: (key, smoothly) => {
            if (!jumpTo(messageId(key), smoothly)) {
                wanted.current = key;
                setAround({ around: key });
            }
        },
    };
}

/** Goes to the message that the address names, for someone who comes from a search. */
export function useArrival(jump: (key: string, smoothly: boolean) => void): void {
    const key = new URLSearchParams(usePage().url.split('?')[1]).get('around');
    const arrive = useEffectEvent(() => {
        if (key) {
            jump(key, false);
        }
    });

    // Once the chat has gone to its end, or that would come last...
    useEffect(() => {
        const frame = requestAnimationFrame(() => arrive());

        return () => cancelAnimationFrame(frame);
    }, []);
}

/** What the page has, and of an earlier part only what it doesn't. */
function both<One extends { id: number }>(latest: One[], earlier: One[] = []): One[] {
    return [...latest, ...earlier.filter(({ id }) => latest.every((one) => one.id !== id))];
}

/** Loads an earlier part of the chat, and keeps it up to date while it's mounted. */
export function LoadEarlier({ around }: { around: Around }) {
    useLiveProp('earlier', around);

    return null;
}
