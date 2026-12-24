import { Head } from '@inertiajs/react';
import { useState } from 'react';

import ImportResult from '@/components/imports/ImportResult';
import ImportReview from '@/components/imports/ImportReview';
import ImportSource from '@/components/imports/ImportSource';
import PageHeader from '@/components/PageHeader';
import type { ImportPreview, Outcome } from '@/lib/imports';

interface Found {
    files: File[];
    preview: ImportPreview;
}

export default function Import({ prompt }: { prompt: string }) {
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
                <h1 className="text-heading3 font-medium">Import from Grok Bot</h1>
            </PageHeader>
            <div className="min-h-0 flex-1 overflow-y-auto p-5 md:p-8">
                <div className="mx-auto max-w-2xl">
                    {!found && (
                        <ImportSource
                            prompt={prompt}
                            onRead={(files, preview) => setFound({ files, preview })}
                        />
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
