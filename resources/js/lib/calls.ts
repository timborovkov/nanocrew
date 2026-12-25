import { router } from '@inertiajs/react';

import { orSay } from '@/lib/saves';
import { shortTime } from '@/lib/time';
import type { CallLine, PhoneCall } from '@/lib/types';

/** How far a call is, in a few words. */
export function callStatus(
    { status, answered_at: answeredAt }: PhoneCall,
    now = new Date(),
): string {
    switch (status) {
        case 'ringing':
            return 'Ringing';
        case 'on_hold':
            return 'On hold. Nobody there hears it';
        case 'talking':
            return answeredAt ? `Talking since ${shortTime(answeredAt, now)}` : 'Talking';
    }
}

/** Whose words these are. */
export function speakerOf({ speaker }: CallLine, nano: string, who: string): string {
    switch (speaker) {
        case 'nano':
            return nano;
        case 'them':
            return who;
        case 'owner':
            return 'You';
        case 'note':
            return '';
    }
}

/** Lines are only ever added at the end, so their place tells them apart. */
export function numbered(said: CallLine[]): (CallLine & { id: number })[] {
    return said.map((line, id) => ({ ...line, id }));
}

/** Write something to the one on the phone. Nobody else there hears it. */
export function writeToCall(
    id: number,
    text: string,
    { onDone, onProblem }: { onDone: () => void; onProblem: (problem: string) => void },
): void {
    router.post(
        `/calls/${id}/messages`,
        { text },
        {
            // Async, or it would cancel a message that's on its way...
            async: true,
            preserveScroll: true,
            preserveState: true,
            ...orSay(onProblem),
            onSuccess: onDone,
        },
    );
}

export function hangUp(id: number, say: (problem: string) => void): void {
    router.delete(`/calls/${id}`, {
        async: true,
        preserveScroll: true,
        preserveState: true,
        ...orSay(say),
    });
}
