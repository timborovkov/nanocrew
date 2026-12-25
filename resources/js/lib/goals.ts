import { router } from '@inertiajs/react';

import { orSay } from '@/lib/saves';
import { shortTime } from '@/lib/time';
import type { Goal } from '@/lib/types';
import { money } from '@/lib/usage';

/** How it's going with what a nano keeps at, in a few words. */
export function goalStatus({ status, note, wakes_at: wakesAt }: Goal, now = new Date()): string {
    if (status === 'needs_you') {
        return note ?? 'It needs you';
    }

    if (status === 'paused') {
        return 'Paused';
    }

    if (wakesAt && new Date(wakesAt) > now) {
        return [`Goes on ${when(wakesAt, now)}`, note].filter(Boolean).join('. ');
    }

    return 'Working on it';
}

/** The clock says enough for today. */
function when(iso: string, now: Date): string {
    const date = new Date(iso);
    const time = date.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });

    return date.toDateString() === now.toDateString()
        ? `at ${time}`
        : `${date.toLocaleDateString([], { weekday: 'short', day: 'numeric', month: 'short' })}, ${time}`;
}

/** Since when, and what the nano used since then, if that's known. */
export function goalFacts({ created_at: since, cost }: Goal, now = new Date()): string {
    return [`Since ${shortTime(since, now)}`, cost ? `${money(cost)} used` : undefined]
        .filter(Boolean)
        .join(' · ');
}

type Say = (problem: string) => void;

const options = (say: Say) => ({
    // Async, or it would cancel a message that's on its way...
    async: true,
    preserveScroll: true,
    preserveState: true,
    ...orSay(say),
});

export function pauseGoal(id: number, say: Say): void {
    router.post(`/goals/${id}/pause`, {}, options(say));
}

export function resumeGoal(id: number, say: Say): void {
    router.post(`/goals/${id}/resume`, {}, options(say));
}

export function endGoal(id: number, say: Say): void {
    router.delete(`/goals/${id}`, options(say));
}
