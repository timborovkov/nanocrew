import { router } from '@inertiajs/react';
import type { RequestPayload } from '@inertiajs/core';

import { messageIn } from '@/lib/message';

/** A message to its nano that an artifact has put together. Only someone who presses Send sends it. */
export interface Offer {
    /** What the frame calls it. */
    id: number;
    text: string;
}

/** The server has the same limit, in `artifact_messages.rs`, and so has the frame. */
const MAX_CHARS = 4000;

/**
 * What a frame wants to have sent. What comes out of here is both what shows and what goes, so all that's tidied
 * is tidied here. Many empty lines could push the rest out of sight.
 */
export function readOffer(offer: unknown): Offer | undefined {
    if (typeof offer !== 'object' || offer === null) {
        return undefined;
    }

    const { id, text } = offer as Record<string, unknown>;

    if (!Number.isSafeInteger(id) || typeof text !== 'string' || text.length > MAX_CHARS) {
        return undefined;
    }

    // No JSON on the server can hold half an emoji...
    const tidy = text
        .toWellFormed()
        .replace(/\r\n?/g, '\n')
        .split('\n')
        .map((line) => line.trimEnd())
        .join('\n')
        .replace(/\n{3,}/g, '\n\n')
        // The server takes these off too, and then the bar would show more than what goes...
        .replace(/^[\s\0\u0085]+|[\s\0\u0085]+$/g, '');

    return tidy ? { id: Number(id), text: tidy } : undefined;
}

const NOT_SENT = 'That wasn’t sent. Try again.';
const UNREACHABLE = 'That wasn’t sent. Check your connection and try again.';
const SIGNED_OUT = 'That wasn’t sent, because you were signed out.';

/** Send it, once someone pressed Send. Returns why it didn't go, if it didn't. */
export function sendOffer(page: number, { text }: Offer): Promise<string | undefined> {
    return askFor(`/pages/${page}/messages`, { text }, ['chat']);
}

/** Send something to a nano, and read these props again. Returns why it didn't go, if it didn't. */
export function askFor(
    address: string,
    data: RequestPayload,
    only: string[],
): Promise<string | undefined> {
    return new Promise((resolve) => {
        let problem: string | undefined = NOT_SENT;

        router.post(address, data, {
            async: true,
            preserveScroll: true,
            preserveState: true,
            preserveUrl: true,
            only,
            onSuccess: ({ component }) => {
                problem = component.startsWith('Auth/') ? SIGNED_OUT : undefined;
            },
            onError: (errors) => {
                problem = Object.values(errors)[0] ?? NOT_SENT;
            },
            onHttpException: ({ data }) => {
                problem = messageIn(data) ?? NOT_SENT;

                return false;
            },
            onNetworkError: () => {
                problem = UNREACHABLE;

                return false;
            },
            onFinish: () => resolve(problem),
        });
    });
}
