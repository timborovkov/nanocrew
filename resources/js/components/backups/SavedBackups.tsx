import { router } from '@inertiajs/react';
import { useRef, useState } from 'react';

import DownloadButton from '@/components/backups/DownloadButton';
import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import { savedText } from '@/lib/backups';
import { ifOffline } from '@/lib/saves';
import { dateAndTime } from '@/lib/time';
import type { SavedBackup } from '@/lib/types';

interface Props {
    saved: SavedBackup[];
    /** Why they can't be listed. */
    problem: string | null;
    timezone: string | null;
}

/** Every backup on the server, with what can be done with it. */
export default function SavedBackups({ saved, problem, timezone }: Props) {
    const [error, setError] = useState<string>();
    const heading = useRef<HTMLHeadingElement>(null);

    function remove(name: string) {
        setError(undefined);
        router.delete(`/settings/backups/${encodeURIComponent(name)}`, {
            preserveScroll: true,
            preserveState: true,
            ...ifOffline(setError),
            onError: ({ backup }) => setError(backup),
            // The button that was pressed is gone, and focus with it...
            onSuccess: () => heading.current?.focus(),
        });
    }

    return (
        <section aria-labelledby="saved">
            <h2
                ref={heading}
                id="saved"
                tabIndex={-1}
                className="mb-3 text-heading3 font-medium outline-none"
            >
                Saved backups
            </h2>
            <Problem text={error ?? problem ?? undefined} className="mb-3" />
            {saved.length === 0 && !problem && (
                <p className="text-body text-muted-foreground">There are none.</p>
            )}
            {saved.length > 0 && (
                <ul className="divide-y rounded-xl border">
                    {saved.map((backup) => {
                        const date = dateAndTime(backup.made_at, timezone);

                        return (
                            <li
                                key={backup.name}
                                className="flex flex-col gap-3 p-3 text-body sm:flex-row sm:items-center"
                            >
                                <div className="min-w-0 flex-1">
                                    <p>{date}</p>
                                    <p className="text-body-sm text-muted-foreground">
                                        {savedText(backup)}
                                    </p>
                                    {backup.kept && <p className="text-body-sm">{backup.kept}</p>}
                                    <p className="font-mono text-label break-all text-muted-foreground">
                                        {backup.name}
                                    </p>
                                </div>
                                <div className="flex gap-2">
                                    <DownloadButton backup={backup} date={date} />
                                    <ConfirmButton
                                        label="Delete"
                                        title={`Delete the backup of ${date}?`}
                                        action="Delete"
                                        size="sm"
                                        onConfirm={() => remove(backup.name)}
                                    >
                                        {backup.kept && `${backup.kept} `}
                                        {saved.length === 1
                                            ? 'It’s the only one here. If you have no copy elsewhere, there’s nothing left to go back to.'
                                            : 'You can’t get it back.'}
                                    </ConfirmButton>
                                </div>
                            </li>
                        );
                    })}
                </ul>
            )}
        </section>
    );
}
