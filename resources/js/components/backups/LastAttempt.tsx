import { dateAndTime } from '@/lib/time';
import type { BackupsCard } from '@/lib/types';

interface Props {
    last: NonNullable<BackupsCard['last']>;
    timezone: string | null;
}

/** How the last backup went, and why if it didn't work. */
export default function LastAttempt({ last, timezone }: Props) {
    const { automatic, worked, problem, notes, at } = last;
    const which = automatic ? 'automatic backup' : 'backup by hand';

    return (
        <div className="mt-3 space-y-1 text-body-sm wrap-anywhere">
            <p className={worked ? 'text-muted-foreground' : 'text-destructive'}>
                The last {which} {worked ? 'worked' : 'failed'}, {dateAndTime(at, timezone)}.
                {problem && ` ${problem}`}
            </p>
            {notes.map((note) => (
                <p key={note} className="text-muted-foreground">
                    {note}
                </p>
            ))}
        </div>
    );
}
