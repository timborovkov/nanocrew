import { useHttp, usePage } from '@inertiajs/react';
import { useState } from 'react';

import CodeToSend from '@/components/messaging/CodeToSend';
import NanoSelect from '@/components/messaging/NanoSelect';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import type { SharedProps } from '@/lib/types';

interface Props {
    /** Where to get a code. */
    url: string;
    /** What to send the code with. */
    command?: string;
    /** Opens the chat to send it in, unless the address comes with the code. */
    open?: (message: string) => string;
    /** What that's called. */
    label: string;
    /** What to do there, until the message that follows. */
    then: string;
}

/**
 * Get a code that links an account in a chat app.
 *
 * It only ever comes back from the request that makes it. It's never a prop, because those stay in
 * the browser's history.
 */
export default function LinkChat({ url, command = 'link', open, label, then }: Props) {
    const { crew } = usePage<SharedProps>().props;
    const { data, setData, post, processing, response } = useHttp<
        { nano_id: number | null },
        { code: string; link?: string }
    >({ nano_id: crew[0]?.id ?? null });
    const [error, setError] = useState<string>();

    if (crew.length === 0) {
        return <p className="text-body">Hire a nano first, so there’s someone to answer.</p>;
    }

    function offer() {
        setError(undefined);
        post(url).catch(() => setError('That didn’t work. Check your connection and try again.'));
    }

    const message = response ? `${command} ${response.code}` : '';
    const address = response ? (response.link ?? open?.(message) ?? '') : '';

    return (
        <div className="space-y-4">
            <NanoSelect
                crew={crew}
                nanoId={data.nano_id}
                onPick={(nano_id) => setData('nano_id', nano_id)}
            />
            <Button disabled={processing || data.nano_id === null} onClick={offer}>
                {response ? 'Get a new code' : 'Get a code'}
            </Button>
            {response && (
                <CodeToSend text={message}>
                    <a
                        href={address}
                        target={address.startsWith('https:') ? '_blank' : undefined}
                        rel="noreferrer"
                        className="font-medium text-link hover:underline"
                    >
                        {label}
                    </a>{' '}
                    {then}
                </CodeToSend>
            )}
            <Problem text={error} />
        </div>
    );
}
