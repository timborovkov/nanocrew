import { usePage } from '@inertiajs/react';
import { useEffect, useRef } from 'react';

import { readByItself, stopReadingIn } from '@/lib/aloud';
import { unlock } from '@/lib/player';
import { currentVoiceChat, sayAnswers, tellIsWorking } from '@/lib/voice-chat';
import type { Chat, Entry, Nano, SharedProps } from '@/lib/types';

/** Where a chat can be read aloud from, or nothing if they turned that off. It stops once they leave. */
export function useListening(place: string): string | undefined {
    const { voice } = usePage<SharedProps>().props;

    useEffect(() => () => stopReadingIn(place), [place]);

    return voice && voice.aloud.speaks !== 'off' ? place : undefined;
}

/** Also reads each new answer of a nano by itself while its chat is open, if they want that. */
export function useReadingAloud(
    nano: Nano,
    chat: Pick<Chat, 'entries' | 'working'>,
): string | undefined {
    const place = `/nanos/${nano.id}`;
    const isWanted = nano.reads_aloud;
    const { entries, working } = chat;
    const newest = newestAnswer(entries);
    const known = useRef(newest);
    const listening = useListening(place);

    useEffect(() => {
        const answers = newAnswers({ entries, working }, known.current);

        known.current = answers.at(-1) ?? known.current;

        // Someone else can have the same chat open, or this person in another tab...
        if (
            isWanted &&
            currentVoiceChat()?.chat !== place &&
            document.visibilityState === 'visible'
        ) {
            answers.forEach((key) => readByItself({ place, key }));
        }
    }, [entries, isWanted, place, working]);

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

    return listening;
}

/** In a voice chat they hear all that the nano says, also what it does next. */
export function useHearing(chat: string, { entries, working }: Pick<Chat, 'entries' | 'working'>) {
    const newest = newestAnswer(entries);
    const known = useRef(newest);

    useEffect(() => {
        const start = entries.findIndex(({ key }) => key === known.current);
        const isGone = known.current !== undefined && start === -1;
        const keys = entries
            .slice(isGone ? entries.length : start + 1)
            .filter(isAnswer)
            .map(({ key }) => key);

        known.current = newestAnswer(entries);
        tellIsWorking(chat, working);
        sayAnswers(chat, keys);
    }, [chat, entries, working]);
}

/** The key of the last thing a nano said to people, once it's saved. What it told another nano isn't. */
export function newestAnswer(entries: Entry[]): string | undefined {
    return entries.findLast(isAnswer)?.key;
}

/**
 * The keys of what a nano answered after the one with this key. That's the last thing it said before
 * someone wrote again, and at the end once it's done. What it said before that were steps on the way.
 */
export function newAnswers(
    { entries, working }: Pick<Chat, 'entries' | 'working'>,
    known: string | undefined,
): string[] {
    const start = entries.findIndex(({ key }) => key === known);

    // What they knew is gone from the page, and nobody can tell what's new...
    if (known !== undefined && start === -1) {
        return working ? [] : [newestAnswer(entries)].filter((key) => key !== undefined);
    }

    const answers: string[] = [];
    let latest: string | undefined;

    for (const entry of entries.slice(start + 1)) {
        if (isAnswer(entry)) {
            latest = entry.key;
        } else if (latest && entry.kind === 'said' && entry.by === 'user') {
            answers.push(latest);
            latest = undefined;
        }
    }

    return latest && !working ? [...answers, latest] : answers;
}

function isAnswer(entry: Entry): boolean {
    return (
        entry.kind === 'said' &&
        entry.by === 'assistant' &&
        entry.at !== undefined &&
        entry.text !== '' &&
        !entry.exchange_id
    );
}
