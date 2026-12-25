import { useHttp, usePage } from '@inertiajs/react';
import { useState } from 'react';

import CodeToSend from '@/components/messaging/CodeToSend';
import NanoSelect from '@/components/messaging/NanoSelect';
import type { Bot } from '@/components/messaging/types';
import { Button } from '@/components/ui/button';
import type { SharedProps } from '@/lib/types';

interface Offered {
    code: string;
    link: string;
}

/**
 * Get a code that links a Telegram account.
 *
 * It only ever comes back from the request that makes it. It's never a prop, because those stay in
 * the browser's history.
 */
export default function LinkTelegram({ bot }: { bot: Bot }) {
    const { crew } = usePage<SharedProps>().props;
    const { data, setData, post, processing, response } = useHttp<
        { nano_id: number | null },
        Offered
    >({ nano_id: crew[0]?.id ?? null });
    const [error, setError] = useState<string>();

    if (crew.length === 0) {
        return <p className="text-body">Hire a nano first, so there’s someone to answer.</p>;
    }

    function offer() {
        setError(undefined);
        post('/settings/messaging/code').catch(() =>
            setError('That didn’t work. Check your connection and try again.'),
        );
    }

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
                <CodeToSend text={`/start ${response.code}`}>
                    <a
                        href={response.link}
                        target="_blank"
                        rel="noreferrer"
                        className="font-medium text-link hover:underline"
                    >
                        Open Telegram
                    </a>{' '}
                    and press Start. Or send this to @{bot.username}:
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
