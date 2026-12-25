import { useHttp, usePage } from '@inertiajs/react';
import { useState } from 'react';

import CodeToSend from '@/components/messaging/CodeToSend';
import NanoSelect from '@/components/messaging/NanoSelect';
import type { SlackApp } from '@/components/messaging/types';
import { Button } from '@/components/ui/button';
import type { SharedProps } from '@/lib/types';

/** Get a code that links a Slack account. As with Telegram's, it's never a prop. */
export default function LinkSlack({ app }: { app: SlackApp }) {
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
        post('/settings/messaging/slack/code').catch(() =>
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
                <CodeToSend text={`link ${response.code}`}>
                    <a
                        href={app.address}
                        target="_blank"
                        rel="noreferrer"
                        className="font-medium text-link hover:underline"
                    >
                        Open the app in Slack
                    </a>{' '}
                    ({app.workspace}) and send it this message:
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
