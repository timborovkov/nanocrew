import { useForm } from '@inertiajs/react';
import { CheckIcon } from 'lucide-react';
import { useState } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { ifOffline } from '@/lib/saves';
import { costOfTrying } from '@/lib/setup';
import type { Connection, MainModel } from '@/lib/types';

interface Props {
    mainModel: MainModel;
    connections: Connection[];
    /** The model that just answered. */
    answered: string | null;
}

/** Asks the model one question, so nobody finds out in their first chat that it doesn't work. */
export default function TryModel({ mainModel, connections, answered }: Props) {
    const test = useForm({ model: '' });
    const [offline, setOffline] = useState<string>();
    const problem = test.errors.model ?? offline;
    const works = answered !== null && !test.processing && !problem;

    function ask() {
        setOffline(undefined);
        test.clearErrors();
        test.transform(() => ({}));
        test.post('/welcome/model-test', {
            preserveScroll: true,
            preserveState: true,
            ...ifOffline(setOffline),
        });
    }

    return (
        <section aria-label="Try it" className="space-y-3">
            <p role="status" className="empty:hidden">
                {works && (
                    <span className="flex items-center gap-2 text-body text-status-working">
                        <CheckIcon className="size-4 shrink-0" />
                        <span className="min-w-0 wrap-anywhere">
                            {answered} answered. It works.
                        </span>
                    </span>
                )}
            </p>
            {!test.processing && problem && (
                <div className="space-y-1">
                    <Problem text={problem} />
                    <p className="text-body-sm text-muted-foreground">
                        Change the key or the model above, or try again.
                    </p>
                </div>
            )}
            <Button
                size="lg"
                variant={works ? 'outline' : 'default'}
                disabled={test.processing}
                onClick={ask}
            >
                {test.processing && <Spinner />}
                {test.processing ? 'Waiting for an answer' : works ? 'Try again' : 'Try it'}
            </Button>
            {!works && (
                <p className="text-body-sm text-muted-foreground">
                    {costOfTrying(mainModel, connections)}
                </p>
            )}
        </section>
    );
}
