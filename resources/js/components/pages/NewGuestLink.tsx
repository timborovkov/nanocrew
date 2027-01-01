import { router, useHttp } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Choice from '@/components/Choice';
import CopyLine from '@/components/CopyLine';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { DAYS, meaningOf, ROLES, USES } from '@/lib/guests';
import type { GuestRole } from '@/lib/guests';
import { NOT_SAVED } from '@/lib/saves';

interface Terms {
    role: GuestRole;
    days: number;
    most_uses: number;
}

interface Made {
    id: number;
    link: string;
}

interface Props {
    /** Where links are made. */
    address: string;
    isApp: boolean;
    nanoName: string;
    /** The links that are still there. */
    open: number[];
    /** The props that list them. */
    only: string[];
}

/** A link only comes back from the request that makes it. */
export default function NewGuestLink({ address, isApp, nanoName, open, only }: Props) {
    const { data, setData, transform, post, processing, errors, response } = useHttp<Terms, Made>({
        role: 'viewer',
        days: 7,
        most_uses: 1,
    });
    const [failure, setFailure] = useState<string>();
    // Once the new one is in the list, it's gone from there when it's used up or ended...
    const [listed, setListed] = useState<number>();
    const isOpen = response && (response.id !== listed || open.includes(response.id));

    function make(event: FormEvent) {
        event.preventDefault();
        setFailure(undefined);
        transform(({ role, days, most_uses }) => ({
            role,
            days: days || null,
            most_uses: most_uses || null,
        }));
        post(address, {
            onSuccess: ({ id }) => {
                router.reload({
                    only,
                    onSuccess: () => setListed(id),
                });
            },
            onNetworkError: () => setFailure(NOT_SAVED),
            onHttpException: () => setFailure(NOT_SAVED),
        }).catch(() => undefined);
    }

    return (
        <form onSubmit={make} className="space-y-3">
            <div className="grid gap-3 sm:grid-cols-2">
                <div className="sm:col-span-2">
                    <Field label="They" hint={meaningOf(data.role, nanoName, isApp)}>
                        {(control) => (
                            <Choice
                                {...control}
                                value={data.role}
                                options={ROLES}
                                onChange={(role) => setData('role', role)}
                            />
                        )}
                    </Field>
                </div>
                <Field label="Who can join">
                    {(control) => (
                        <Choice
                            {...control}
                            value={data.most_uses}
                            options={USES}
                            onChange={(uses) => setData('most_uses', uses)}
                        />
                    )}
                </Field>
                <Field label="The link works">
                    {(control) => (
                        <Choice
                            {...control}
                            value={data.days}
                            options={DAYS}
                            onChange={(days) => setData('days', days)}
                        />
                    )}
                </Field>
            </div>
            <Button type="submit" variant="secondary" size="sm" disabled={processing}>
                Create link
            </Button>
            {isOpen && (
                <div className="space-y-1.5">
                    <CopyLine label="Link" text={response.link} />
                    <p role="status" className="text-body-sm text-warning">
                        Copy it now. You can’t see the link again.
                    </p>
                </div>
            )}
            <Problem text={failure ?? errors.role} />
        </form>
    );
}
