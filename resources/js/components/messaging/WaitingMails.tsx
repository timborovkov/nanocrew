import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import type { MailAccount, WaitingMail } from '@/components/messaging/types';
import { Button } from '@/components/ui/button';
import { reveal } from '@/lib/reveal';
import { ifOffline, inBackground } from '@/lib/saves';
import { dateAndTime } from '@/lib/time';
import type { SharedProps } from '@/lib/types';

/** Mails whose sender is proven, but not what exactly they say. So their sender looks at them first. */
export default function WaitingMails({ account }: { account: MailAccount }) {
    if (account.waiting.length === 0) {
        return null;
    }

    return (
        <section id="waiting" aria-labelledby="waiting-mails" className="mt-6 scroll-mt-20">
            <h3 id="waiting-mails" className="text-body font-medium">
                Waiting for you
            </h3>
            <p className="mt-1 mb-3 text-body-sm text-muted-foreground">
                These are from your address, but their signature leaves open what exactly they say,
                so someone could have changed them on the way. Pass on the ones that say what you
                wrote.
            </p>
            <ul className="space-y-3">
                {account.waiting.map((mail) => (
                    <Mail key={mail.id} mail={mail} from={account.address} />
                ))}
            </ul>
        </section>
    );
}

function Mail({ mail, from }: { mail: WaitingMail; from: string }) {
    const { timezone } = usePage<SharedProps>().props;
    const [error, setError] = useState<string>();
    const [busy, setBusy] = useState(false);
    const url = `/settings/messaging/mails/${mail.id}`;
    const date = dateAndTime(mail.sent_at, timezone);
    const options = {
        ...inBackground,
        ...ifOffline(setError),
        onStart: () => setBusy(true),
        onError: (errors: Record<string, string>) => setError(errors.mail),
        onFinish: () => setBusy(false),
    };

    return (
        <li className="space-y-3 rounded-xl border p-4">
            <p className="text-body-sm wrap-anywhere text-muted-foreground">
                From {from}, <time dateTime={mail.sent_at}>{date}</time>
            </p>
            <pre
                tabIndex={0}
                aria-label={`The mail from ${date}`}
                className="max-h-96 overflow-auto font-sans text-body wrap-anywhere whitespace-pre-wrap outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
            >
                {reveal(mail.text)}
            </pre>
            {mail.nanos.length === 0 && (
                <p className="text-body-sm text-warning">The nano it’s for isn’t there any more.</p>
            )}
            {error && (
                <p role="alert" className="text-body-sm text-destructive">
                    {error}
                </p>
            )}
            <div className="flex flex-wrap gap-2">
                {mail.nanos.length > 0 && (
                    <Button
                        size="sm"
                        disabled={busy}
                        className="h-auto max-w-full whitespace-normal"
                        onClick={() => {
                            setError(undefined);
                            router.post(url, {}, options);
                        }}
                    >
                        Pass on to {mail.nanos.map(reveal).join(', ')}
                    </Button>
                )}
                <ConfirmButton
                    label="Delete"
                    title="Delete this mail?"
                    action="Delete"
                    size="sm"
                    disabled={busy}
                    onConfirm={() => router.delete(url, options)}
                >
                    No nano gets it. It stays in the mailbox.
                </ConfirmButton>
            </div>
        </li>
    );
}
