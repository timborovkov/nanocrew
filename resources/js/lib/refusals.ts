import { router } from '@inertiajs/react';

type Errors = Record<string, string>;

interface Answer {
    status: number;
    data: unknown;
}

interface Callbacks {
    onError: (errors: Errors) => void;
    onHttpException: (answer: Answer) => boolean | void;
}

/**
 * Give a refused save to the form that sent it. Called once, before the first page.
 *
 * The server answers a refusal directly instead of leaving it in the session, where another tab
 * could take it. Inertia would show that answer as a failure, so this makes it a normal error.
 */
export function readRefusals(): void {
    router.on('start', (event) => {
        // This is the visit itself, and it runs these when the answer is in...
        const visit = event.detail.visit as unknown as Callbacks;
        const fail = visit.onHttpException;

        visit.onHttpException = (answer) => {
            const errors = refusal(answer);

            if (!errors) {
                return fail(answer);
            }

            visit.onError(errors);

            return false;
        };
    });
}

/** What was wrong with each field, or nothing if it failed for another reason. */
export function refusal({ status, data }: Answer): Errors | null {
    if (status !== 422 || typeof data !== 'object' || data === null || !('errors' in data)) {
        return null;
    }

    const messages = Object.entries(data.errors as Record<string, string[]>);

    return Object.fromEntries(messages.map(([field, [first = '']]) => [field, first]));
}
