import { useHttp, usePage } from '@inertiajs/react';
import { useState } from 'react';

import CodeToSend from '@/components/messaging/CodeToSend';
import NanoSelect from '@/components/messaging/NanoSelect';
import { Button } from '@/components/ui/button';
import type { SharedProps } from '@/lib/types';

interface Props {
    /** Where to get a code. */
    url: string;
    /** Opens the chat to send it in, and what that's called. */
    open: (message: string) => string;
    label: string;
    /** Whose chat it is. */
    owner: string;
}

/** Get a code that links an account in a chat app. As with Telegram's, it's never a prop. */
export default function LinkChat({ url, open, label, owner }: Props) {
    const { crew } = usePage<SharedProps>().props;
    const { data, setData, post, processing, response } = useHttp<
        { nano_id: number | null },
        { code: string }
    >({ nano_id: crew[0]?.id ?? null });
    const [error, setError] = useState<string>();

    if (crew.length === 0) {
        return <p className="text-body">Hire a nano first, so there’s someone to answer.</p>;
    }

    function offer() {
        setError(undefined);
        post(url).catch(() => setError('That didn’t work. Check your connection and try again.'));
    }

    const address = response ? open(`link ${response.code}`) : '';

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
                <CodeToSend text={`link ${response.code}`}>
                    <a
                        href={address}
                        target={address.startsWith('https:') ? '_blank' : undefined}
                        rel="noreferrer"
                        className="font-medium text-link hover:underline"
                    >
                        {label}
                    </a>{' '}
                    ({owner}) and send it this message:
                </CodeToSend>
            )}
            {error && (
                <p role="alert" className="text-body-sm text-destructive">
                    {error}
                </p>
            )}
        </div>
    );
}
