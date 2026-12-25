import { router } from '@inertiajs/react';

import { orSay } from '@/lib/saves';
import { shortTime } from '@/lib/time';
import type { Meeting } from '@/lib/types';

export type MeetingService = 'own_vexa' | 'vexa' | 'recall';

interface Service {
    id: MeetingService | 'off';
    label: string;
    /** What someone should know before they choose it. */
    about: string;
    /** Where to get what it needs. */
    keyHint?: string;
}

export const SERVICES: [Service, ...Service[]] = [
    {
        id: 'off',
        label: 'Off',
        about: 'Nanos can’t join meetings, so nobody hears any.',
    },
    {
        id: 'own_vexa',
        label: 'Your own Vexa',
        about: 'Free and open source. You run it on a server of yours, with a speech model that you choose there. If that runs on your server too, what’s said in your meetings stays with you.',
        keyHint: 'Vexa shows one when you set it up.',
    },
    {
        id: 'vexa',
        label: 'Vexa',
        about: 'You pay Vexa by the hour. It hears everything that’s said and writes it down. No recording is kept, and Nanocrew deletes the text there once it’s here.',
        keyHint: 'Copy it from your account at vexa.ai.',
    },
    {
        id: 'recall',
        label: 'Recall.ai',
        about: 'You pay Recall.ai by the hour. It records the sound of the meeting and writes it down. Nanocrew deletes the recording there once the text is here, and after a day it goes by itself.',
        keyHint: 'Make one in your dashboard at recall.ai. It works for every region.',
    },
];

/** How far a nano is with a meeting, in a few words. */
export function meetingStatus({ status, joined_at: joinedAt }: Meeting, now = new Date()): string {
    switch (status) {
        case 'joining':
            return 'On its way';
        case 'waiting':
            return 'Waiting for someone there to let it in';
        case 'listening':
            return joinedAt ? `Listening since ${shortTime(joinedAt, now)}` : 'Listening';
        case 'leaving':
            return 'Leaving';
        case 'writing_up':
            return 'It’s over. Getting what was said';
    }
}

export function leaveMeeting(id: number, say: (problem: string) => void): void {
    router.delete(`/meetings/${id}`, {
        // Async, or it would cancel a message that's on its way...
        async: true,
        preserveScroll: true,
        preserveState: true,
        ...orSay(say),
    });
}
