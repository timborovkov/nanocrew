import { router } from '@inertiajs/react';

import { reveal } from '@/lib/reveal';
import { inBackground, orSay } from '@/lib/saves';
import type { AskedQuestion, ToolUse } from '@/lib/types';

interface Option {
    label: string;
    /** What it means or leads to. */
    about: string;
}

/** What a nano asked with options to click, and how it stands. */
export interface Asked {
    id: number;
    text: string;
    options: Option[];
    status: AskedQuestion['status'];
    /** Which one they clicked, counted from zero. */
    picked: number | null;
}

/**
 * The question that a call asked, if it did. While its step isn't saved yet, nothing says how it stands, and
 * nobody can have answered it.
 */
export function askedQuestion(use: ToolUse): Asked | undefined {
    const value = use.output?.value as { question?: unknown } | null | undefined;
    const { question, options } = use.arguments;

    if (
        !['ask_question', 'ask_owner'].includes(use.tool) ||
        use.failed ||
        use.denied ||
        typeof value?.question !== 'number' ||
        !Array.isArray(options)
    ) {
        return undefined;
    }

    return {
        id: value.question,
        text: shown(question),
        options: options.map((option: Record<string, unknown> | null) => ({
            label: inOneLine(option?.label),
            about: inOneLine(option?.explanation),
        })),
        status: use.question?.status ?? 'open',
        picked: use.question?.picked ?? null,
    };
}

/** The question as it is once they clicked, before the server has answered. */
export function withClick(asked: Asked, clicked: number | undefined): Asked {
    return clicked === undefined || asked.status !== 'open'
        ? asked
        : { ...asked, status: 'answered', picked: clicked };
}

/** What to know about it, in a line under the question. */
export function howItStands({ status, options, picked }: Asked): string {
    switch (status) {
        case 'open':
            return 'Pick one, or write your own answer.';
        case 'answered':
            return `You picked “${options[picked ?? -1]?.label ?? ''}”.`;
        case 'passed_over':
            return 'You wrote something else.';
        case 'replaced':
            return 'A newer question took its place.';
    }
}

/** Send an option as their message. `onProblem` hears why that didn't work. */
export function pick(id: number, option: number, onProblem: (problem: string) => void): void {
    router.post(
        `/questions/${id}/answer`,
        { option },
        {
            ...inBackground,
            ...orSay(onProblem),
            onError: (errors) => onProblem(Object.values(errors)[0] ?? ''),
        },
    );
}

function shown(value: unknown): string {
    return typeof value === 'string' ? reveal(value) : '';
}

function inOneLine(value: unknown): string {
    return shown(value).split(/\s+/u).join(' ').trim();
}
