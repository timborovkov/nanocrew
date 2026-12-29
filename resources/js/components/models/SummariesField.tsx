import { router } from '@inertiajs/react';

import Choice from '@/components/Choice';
import Field from '@/components/Field';
import { AUTOMATIC, summaryChoices, summaryHint } from '@/lib/models';
import type { Summaries } from '@/lib/models';
import { inBackground, inTurn } from '@/lib/saves';
import { orToast } from '@/lib/toasts';

/** How long chats get before their older part is summed up. */
export default function SummariesField({ summaries }: { summaries: Summaries }) {
    return (
        <Field label="Summarize long chats at" hint={summaryHint(summaries)}>
            {(control) => (
                <Choice
                    {...control}
                    value={summaries.at === null ? AUTOMATIC : String(summaries.at)}
                    options={summaryChoices(summaries)}
                    onChange={(next) => save(next === AUTOMATIC ? null : Number(next))}
                />
            )}
        </Field>
    );
}

function save(at: number | null) {
    inTurn((done) =>
        router.put(
            '/settings/summaries',
            { at },
            {
                ...inBackground,
                ...orToast,
                optimistic: ({ summaries }) => ({
                    summaries: { ...(summaries as Summaries), at },
                }),
                onFinish: done,
            },
        ),
    );
}
