import { Head, Link, usePage } from '@inertiajs/react';

import PasteLink from '@/components/guests/PasteLink';
import { Mark } from '@/components/Logo';
import { buttonVariants } from '@/components/ui/button-variants';
import { isInstalled } from '@/lib/install';
import { isForGuests, isForOutsiders } from '@/lib/outsiders';

/** In place of what servers say when a handler had nothing of its own to say. */
const PLAIN: Partial<Record<string, [title: string, advice: string]>> = {
    'Not Found': ['There’s nothing here', 'It may be deleted, or in a space you aren’t in.'],
    Forbidden: ['You can’t open this', 'Ask an owner of the space, or whoever runs this Nanocrew.'],
    'Too Many Requests': ['That was a lot at once', 'Try again in a minute.'],
    'Server Error': ['Something went wrong', 'Try again in a moment.'],
};

export default function ErrorPage({ error }: { error: { status: number; message: string } }) {
    const { url } = usePage();

    // Someone with a link to a page has no crew to go back to...
    if (isForOutsiders(url)) {
        return <SharedPageError status={error.status} isGuest={isForGuests(url)} />;
    }

    const [title, advice] = PLAIN[error.message] ?? [error.message];

    return (
        <main className="flex min-h-dvh flex-col items-center justify-center gap-5 px-6 text-center">
            <Head title={title} />
            <Mark label="Nanocrew" className="mb-1 size-12" />
            <div className="space-y-2">
                <h1 className="text-heading2 font-semibold">{title}</h1>
                {advice && <p className="text-body text-muted-foreground">{advice}</p>}
            </div>
            <Link href="/" className={buttonVariants({ variant: 'secondary' })}>
                Back to your crew
            </Link>
        </main>
    );
}

function SharedPageError({ status, isGuest }: { status: number; isGuest: boolean }) {
    const isShut = isGuest && status === 404;
    const [title, advice] = isShut
        ? ['You can’t open this', 'Ask whoever shared it with you for a new link.']
        : whatHappened(status);

    // An app on a home screen has no address bar, and an iPhone may not have told it who they are...
    if (isShut && isInstalled()) {
        return <PasteLink />;
    }

    return (
        <main className="flex min-h-dvh flex-col items-center justify-center gap-2 px-6 text-center">
            <Head title={title} />
            <Mark label="Nanocrew" className="mb-4 size-12" />
            <h1 className="text-heading2 font-semibold">{title}</h1>
            <p className="text-body text-muted-foreground">{advice}</p>
        </main>
    );
}

function whatHappened(status: number): [title: string, advice: string] {
    switch (status) {
        case 404:
            return ['This link doesn’t work', 'Ask whoever sent it to you for a new one.'];
        case 429:
            return ['Too many visits', 'Try again in a minute.'];
        default:
            return ['Something went wrong', 'Try again in a moment.'];
    }
}
