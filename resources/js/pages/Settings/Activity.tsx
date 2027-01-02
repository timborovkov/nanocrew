import { Head, router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import LogFilters from '@/components/activity/LogFilters';
import type { Option } from '@/components/activity/LogFilters';
import LogLine from '@/components/activity/LogLine';
import Choice from '@/components/Choice';
import Problem from '@/components/Problem';
import Segments from '@/components/Segments';
import Intro from '@/components/settings/Intro';
import Setting from '@/components/settings/Setting';
import { Button } from '@/components/ui/button';
import { NO_FILTER, byDay, queryOf } from '@/lib/activity-log';
import type { Log, LogFilter, LogView } from '@/lib/activity-log';
import { inBackground, orSay } from '@/lib/saves';
import type { SharedProps } from '@/lib/types';

const GUIDE = 'https://github.com/timborovkov/nanocrew/blob/main/docs/activity.md';

const VIEWS: Record<LogView, string> = {
    mine: 'Yours',
    space: 'This space',
    install: 'This install',
};

const ABOUT: Record<LogView, string> = {
    mine: 'What you did, and what nanos did for you. The owners of a space see what happened in it too. Of calls, payments, connected apps and other private work, they only see that it happened.',
    space: 'What people and nanos did in this space. Of someone else’s calls, payments, connected apps and other private work, you only see that it happened. Changes to their own rules and connections aren’t here.',
    install:
        'Logins, accounts and changes to this install. What happens inside spaces is only for the people in them.',
};

const KEPT = [
    { value: 'ninety_days', label: '90 days' },
    { value: 'one_year', label: 'One year' },
    { value: 'two_years', label: 'Two years' },
    { value: 'forever', label: 'Forever' },
] as const;

type KeptFor = (typeof KEPT)[number]['value'];

interface Props {
    log: Log;
    areas: Option[];
    decisions: Option[];
    keptFor: KeptFor;
}

/** Who did what, and who allowed it. */
export default function Activity({ log, areas, decisions, keptFor }: Props) {
    const { runsInstall } = usePage<SharedProps>().props;
    const { view, views, filter, entries } = log;
    const go = (to: LogView, chosen: LogFilter, before?: number) =>
        router.get('/settings/activity', queryOf(to, chosen, before), {
            preserveState: true,
            preserveScroll: before === undefined,
            replace: before === undefined,
        });
    const isFiltered = Object.values(filter).some((value) => value !== null);
    const last = entries.at(-1);

    return (
        <>
            <Head title="Activity" />
            <Intro>
                <p>{ABOUT[view]}</p>
                <p>
                    It never holds what anyone wrote.{' '}
                    <a
                        href={GUIDE}
                        target="_blank"
                        rel="noreferrer"
                        className="text-link underline underline-offset-4"
                    >
                        What’s in here, and what isn’t
                    </a>
                </p>
            </Intro>
            <div className="space-y-6">
                <div className="flex flex-wrap items-center gap-x-4 gap-y-3">
                    {views.length > 1 && (
                        <Segments
                            label="Whose"
                            value={view}
                            options={views.map((value) => ({ value, label: VIEWS[value] }))}
                            onChange={(to) => go(to, NO_FILTER)}
                        />
                    )}
                    <LogFilters
                        key={view}
                        log={log}
                        areas={areas}
                        decisions={decisions}
                        onFilter={(change) => go(view, { ...filter, ...change })}
                    />
                </div>
                {entries.length === 0 && (
                    <p className="text-body text-muted-foreground">
                        {isFiltered ? 'Nothing like that.' : 'Nothing yet.'}
                    </p>
                )}
                {byDay(entries).map(({ day, folds }) => (
                    <section key={day} aria-label={day} className="space-y-2">
                        <h2 className="text-body-sm font-medium text-muted-foreground">{day}</h2>
                        <ul className="divide-y rounded-xl border">
                            {folds.map((fold) => (
                                <LogLine key={fold[0]?.id} fold={fold} />
                            ))}
                        </ul>
                    </section>
                ))}
                {(log.before !== null || log.has_more) && (
                    <div className="flex flex-wrap gap-2">
                        {log.before !== null && (
                            <Button variant="outline" onClick={() => go(view, filter)}>
                                Back to the newest
                            </Button>
                        )}
                        {log.has_more && last && (
                            <Button variant="outline" onClick={() => go(view, filter, last.id)}>
                                Older
                            </Button>
                        )}
                    </div>
                )}
                {view === 'install' && runsInstall ? (
                    <Keeping keptFor={keptFor} />
                ) : (
                    <p className="text-body-sm text-muted-foreground">
                        {keptFor === 'forever'
                            ? 'Entries are kept forever here.'
                            : `Entries are deleted after ${KEPT.find(({ value }) => value === keptFor)?.label.toLowerCase()}.`}
                    </p>
                )}
            </div>
        </>
    );
}

function Keeping({ keptFor }: { keptFor: KeptFor }) {
    const [error, setError] = useState<string>();

    function save(next: KeptFor) {
        setError(undefined);
        router.put(
            '/settings/activity',
            { kept_for: next },
            { ...inBackground, ...orSay(setError), optimistic: () => ({ keptFor: next }) },
        );
    }

    return (
        <Setting
            id="kept"
            title="How long entries are kept"
            about="For everyone here. Chats and files have nothing to do with it. Older entries are deleted at once."
        >
            <Choice
                aria-label="How long entries are kept"
                className="max-w-60"
                value={keptFor}
                options={KEPT}
                onChange={save}
            />
            <Problem text={error} />
        </Setting>
    );
}
