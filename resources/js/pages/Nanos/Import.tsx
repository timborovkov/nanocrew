import { Head } from '@inertiajs/react';
import { useState } from 'react';

import Choice from '@/components/Choice';
import Field from '@/components/Field';
import ImportResult from '@/components/imports/ImportResult';
import ImportReview from '@/components/imports/ImportReview';
import ImportSource from '@/components/imports/ImportSource';
import PageHeader from '@/components/PageHeader';
import { SOURCES } from '@/lib/imports';
import type { ImportPreview, Outcome, Source } from '@/lib/imports';

interface Found {
    source: Source;
    files: File[];
    preview: ImportPreview;
}

interface Props {
    /** What to send to a bot there, so that it writes everything down. */
    prompts: { grok_bot: string; assistant: string };
}

export default function Import({ prompts }: Props) {
    const [source, setSource] = useState<Source>('grok_bot');
    const [found, setFound] = useState<Found>();
    const [outcome, setOutcome] = useState<Outcome>();

    function startOver() {
        setFound(undefined);
        setOutcome(undefined);
    }

    return (
        <div className="flex h-full flex-col">
            <Head title="Import" />
            <PageHeader>
                <h1 className="text-heading3 font-medium">Import</h1>
            </PageHeader>
            <div data-scroller className="min-h-0 flex-1 overflow-y-auto p-5 md:p-8">
                <div className="mx-auto max-w-2xl">
                    {!found && (
                        <div className="space-y-8">
                            <Field label="From">
                                {(control) => (
                                    <Choice
                                        {...control}
                                        value={source}
                                        options={SOURCES}
                                        className="max-w-sm"
                                        onChange={setSource}
                                    />
                                )}
                            </Field>
                            <ImportSource
                                key={source}
                                source={source}
                                prompts={prompts}
                                onRead={(from, files, preview) =>
                                    setFound({ source: from, files, preview })
                                }
                            />
                        </div>
                    )}
                    {/* It stays as it was, so what failed can be tried again... */}
                    {found && (
                        <div hidden={outcome !== undefined}>
                            <ImportReview
                                key={found.preview.key}
                                {...found}
                                onDone={setOutcome}
                                onStartOver={startOver}
                            />
                        </div>
                    )}
                    {outcome && (
                        <ImportResult
                            outcome={outcome}
                            onRetry={() => setOutcome(undefined)}
                            onStartOver={startOver}
                        />
                    )}
                </div>
            </div>
        </div>
    );
}
