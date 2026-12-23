import { Head, router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import LastAttempt from '@/components/backups/LastAttempt';
import SavedBackups from '@/components/backups/SavedBackups';
import ScheduleForm from '@/components/backups/ScheduleForm';
import CopyLine from '@/components/CopyLine';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { stepText } from '@/lib/backups';
import { fileSize } from '@/lib/files';
import { ifOffline } from '@/lib/saves';
import type { BackupsCard, SharedProps } from '@/lib/types';

export default function Backups({ backups }: { backups: BackupsCard }) {
    const { timezone } = usePage<SharedProps>().props;
    const { schedule, last, making, saved } = backups;
    const off = saved.some(({ automatic }) => automatic)
        ? 'Automatic backups are off. '
        : 'There are no automatic backups yet. ';

    return (
        <div className="space-y-8">
            <Head title="Backups" />
            <section aria-labelledby="backups">
                <h2 id="backups" className="mb-1 text-heading3 font-medium">
                    Backups
                </h2>
                <p className="mb-4 text-body text-muted-foreground">
                    {!schedule.enabled && off}A backup is one file with everyone’s chats, pages and
                    sent files, and every saved key.
                    {backups.files_at &&
                        ` Nanos’ own files are at ${backups.files_at}, so they aren’t in it.`}
                </p>
                <Now making={making} />
                {last && <LastAttempt last={last} timezone={timezone} />}
            </section>
            <ScheduleForm backups={backups} timezone={timezone} />
            <SavedBackups saved={saved} problem={backups.problem} timezone={timezone} />
            <Elsewhere newest={saved[0]?.name} />
        </div>
    );
}

/** Starts a backup, and shows how far one is, whoever started it. */
function Now({ making }: Pick<BackupsCard, 'making'>) {
    const [error, setError] = useState<string>();
    const [starting, setStarting] = useState(false);

    function start() {
        setError(undefined);
        setStarting(true);
        router.post(
            '/settings/backups',
            {},
            {
                preserveScroll: true,
                preserveState: true,
                ...ifOffline(setError),
                onError: ({ backup }) => setError(backup),
                onFinish: () => setStarting(false),
            },
        );
    }

    return (
        <div className="space-y-2">
            {/* It stays there while one is made, so whoever pressed it keeps their place... */}
            <Button
                disabled={starting || making !== null}
                focusableWhenDisabled
                className="data-disabled:opacity-50"
                onClick={start}
            >
                {making ? 'Backing up' : 'Back up now'}
            </Button>
            {making && (
                <p className="flex items-center gap-2 text-body-sm text-muted-foreground">
                    <Spinner role="presentation" aria-label={undefined} />
                    <span>
                        <span role="status">{stepText(making)}</span>
                        {making.bytes > 0 && `, ${fileSize(making.bytes)} so far`}. You can leave
                        this page.
                    </span>
                </p>
            )}
            <Problem text={error} />
        </div>
    );
}

/** What these backups don't save anyone from, and how to use one. */
function Elsewhere({ newest }: { newest: string | undefined }) {
    const file = `storage/backups/${newest ?? 'FILE'}`;

    return (
        <section aria-labelledby="elsewhere" className="space-y-3">
            <h2 id="elsewhere" className="text-heading3 font-medium">
                If something breaks
            </h2>
            <p className="text-body text-muted-foreground">
                Backups are on the same disk as Nanocrew. If that disk breaks, they’re gone too, so
                copy them to another machine now and then.
            </p>
            <p className="text-body text-muted-foreground">
                To go back to one, Nanocrew has to be stopped, so you can’t do it here. What came
                after the backup is lost. With Docker Compose, run these on the server:
            </p>
            <CopyLine label="Stop" text="docker compose stop nanocrew" />
            <CopyLine
                label="Restore"
                text={`docker compose run --rm nanocrew nanocrew restore --replace ${file}`}
            />
            <CopyLine label="Start" text="docker compose up --detach --wait" />
            <p className="text-body-sm text-muted-foreground">
                docs/backups.md says how to do it on Railway, from source and on a new machine.
            </p>
        </section>
    );
}
