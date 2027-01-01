import { Head, router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import Intro from '@/components/settings/Intro';
import Setting from '@/components/settings/Setting';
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

const GUIDE = 'https://github.com/timborovkov/nanocrew/blob/main/docs/backups.md';

export default function Backups({ backups }: { backups: BackupsCard }) {
    const { timezone } = usePage<SharedProps>().props;
    const { schedule, last, making, saved } = backups;
    const off = saved.some(({ automatic }) => automatic)
        ? 'Automatic backups are off. '
        : 'There are no automatic backups yet. ';

    return (
        <>
            <Head title="Backups" />
            <Intro>
                {!schedule.enabled && off}A backup is one file with everyone’s chats, pages and sent
                files, and every saved key.
                {backups.files_at &&
                    ` Nanos’ own files are at ${backups.files_at}, so they aren’t in it.`}
            </Intro>

            <Setting id="backups" title="Make a backup" className="space-y-4">
                <Now making={making} />
                {last && <LastAttempt last={last} timezone={timezone} />}
            </Setting>
            <ScheduleForm backups={backups} timezone={timezone} />
            <SavedBackups saved={saved} problem={backups.problem} timezone={timezone} />
            <Elsewhere newest={saved[0]?.name} />
        </>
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
        <Setting
            id="elsewhere"
            title="If something breaks"
            about={
                <>
                    <p>
                        Backups are on the same disk as Nanocrew. If that disk breaks, they’re gone
                        too, so copy them to another machine now and then.
                    </p>
                    <p>
                        To go back to one, Nanocrew has to be stopped, so you can’t do it here. What
                        came after the backup is lost. With Docker Compose, run these on the server.
                    </p>
                </>
            }
            className="space-y-3"
        >
            <CopyLine label="Stop" text="docker compose stop nanocrew" />
            <CopyLine
                label="Restore"
                text={`docker compose run --rm nanocrew nanocrew restore --replace ${file}`}
            />
            <CopyLine label="Start" text="docker compose up --detach --wait" />
            <p className="text-body-sm text-muted-foreground">
                On Railway, from source or on a new machine,{' '}
                <a
                    href={GUIDE}
                    target="_blank"
                    rel="noreferrer"
                    className="text-link hover:underline"
                >
                    it goes a little differently
                </a>
                .
            </p>
        </Setting>
    );
}
