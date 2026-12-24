import { router, useHttp } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import { whyNoPasskey } from '@/lib/passkeys';

type Answer = Record<string, string | string[] | null>;
type Errors = Record<string, string>;

interface Steps<Options> {
    /** What the device does with what the server asked for. */
    respond: (options: Options, signal: AbortSignal) => Promise<Answer>;
    onSuccess?: () => void;
    /** Before anything else, they have to show that it's them. */
    onConfirm?: () => void;
}

/**
 * Something done with a passkey: the server gives a challenge, the device answers it, and the answer
 * goes to `url`.
 */
export function usePasskey<Options>(url: string) {
    const { post } = useHttp<Record<string, never>, Options>({});
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string>();
    const asking = useRef<AbortController>(undefined);

    // Otherwise the browser would go on asking for something that's no longer on the page...
    useEffect(() => () => asking.current?.abort(), []);

    async function start({ respond, onSuccess, onConfirm }: Steps<Options>) {
        setError(undefined);
        setBusy(true);

        const refuse = (errors: Errors) => {
            if (errors.confirm && onConfirm) {
                onConfirm();
            } else {
                setError(Object.values(errors)[0]);
            }
        };
        const fail = (reason?: unknown) => {
            setError(whyNoPasskey(reason));

            return false;
        };

        const controller = new AbortController();
        asking.current = controller;
        let refused = false;
        let answer: Answer;

        try {
            const options = await post(`${url}/challenge`, {
                onError: (errors) => {
                    refused = true;
                    refuse(errors);
                },
            });
            answer = await respond(options, controller.signal);
        } catch (reason) {
            setBusy(false);

            if (!refused) {
                fail(reason);
            }

            return;
        }

        router.post(url, answer, {
            preserveScroll: true,
            // Whatever waits for this to be confirmed is still on the page...
            preserveState: true,
            onSuccess,
            onError: refuse,
            onNetworkError: () => fail(),
            onHttpException: () => fail(),
            onFinish: () => setBusy(false),
        });
    }

    return { start, busy, error, clear: () => setError(undefined) };
}
