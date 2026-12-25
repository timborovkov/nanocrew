import { useEffect, useRef } from 'react';

import { readByItself, stopReadingIn } from '@/lib/aloud';
import { useDictation } from '@/lib/dictation';
import { unlock } from '@/lib/player';
import type { Chat, Nano } from '@/lib/types';

/** Stop reading a chat aloud once they leave it. */
export function useLeaving(place: string): void {
    useEffect(() => () => stopReadingIn(place), [place]);
}

/** Read each new answer of a nano aloud, if they want that, while its chat is open. */
export function useReadingAloud(nano: Nano, chat: Pick<Chat, 'entries' | 'working'>): void {
    const place = `/nanos/${nano.id}`;
    const isWanted = nano.reads_aloud;
    const isSpeaking = useDictation() !== undefined;
    const newest = newestAnswer(chat);
    const latest = chat.working ? undefined : newest;
    const known = useRef(newest);

    useLeaving(place);

    useEffect(() => {
        if (latest === undefined || latest === known.current) {
            return;
        }

        known.current = latest;

        // Someone else can have the same chat open, or this person in another tab...
        if (isWanted && !isSpeaking && document.visibilityState === 'visible') {
            readByItself({ place, key: latest });
        }
    }, [isSpeaking, isWanted, latest, place]);

    useEffect(() => {
        if (!isWanted) {
            return;
        }

        document.addEventListener('click', unlock);
        document.addEventListener('keydown', unlock);

        return () => {
            document.removeEventListener('click', unlock);
            document.removeEventListener('keydown', unlock);
        };
    }, [isWanted]);
}

/** The key of the last thing a nano said to people, once it's saved. What it told another nano isn't. */
export function newestAnswer({ entries }: Pick<Chat, 'entries'>): string | undefined {
    return entries.findLast(
        (entry) =>
            entry.kind === 'said' &&
            entry.by === 'assistant' &&
            entry.at !== undefined &&
            entry.text !== '' &&
            !entry.exchange_id,
    )?.key;
}
