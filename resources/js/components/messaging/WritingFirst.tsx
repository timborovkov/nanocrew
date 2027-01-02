import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import type { Mailbox } from '@/components/messaging/types';
import NumberField from '@/components/NumberField';
import Problem from '@/components/Problem';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { ifOffline } from '@/lib/saves';

/** Whether nanos may write to people who never wrote to them. Only for whoever installed Nanocrew. */
export default function WritingFirst({ mailbox }: { mailbox: Mailbox }) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, put, processing, errors, isDirty, recentlySuccessful } = useForm({
        writes_first: mailbox.writes_first ?? false,
        most_a_day: mailbox.most_a_day ?? 20,
    });

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        put('/settings/messaging/mailbox/writing', {
            preserveScroll: true,
            ...ifOffline(setOffline),
        });
    }

    return (
        <form onSubmit={save} className="space-y-4">
            <SwitchField
                label="Nanos may write to people first"
                hint="Each from its own address, and only after its owner has seen the mail. It also needs Mail from others turned on in the nano’s profile, so that answers reach it. While this is off, nanos only answer."
                error={errors.writes_first}
                checked={data.writes_first}
                onChange={(writes) =>
                    setData({
                        writes_first: writes,
                        // Nobody could see or fix what's wrong with a number that isn't shown...
                        most_a_day: writes ? data.most_a_day : (mailbox.most_a_day ?? 20),
                    })
                }
            />
            {data.writes_first && (
                <NumberField
                    label="Most people a day, for all nanos together"
                    hint="A mail to three people counts as three. Your provider can block a mailbox that suddenly sends a lot, so start low."
                    value={data.most_a_day}
                    error={errors.most_a_day}
                    min={1}
                    max={500}
                    onChange={(most) => setData('most_a_day', most)}
                />
            )}
            <div className="flex items-center gap-3">
                <Button type="submit" variant="secondary" disabled={processing || !isDirty}>
                    Save
                </Button>
                <p role="status" className="text-body-sm text-muted-foreground">
                    {recentlySuccessful && !isDirty ? 'Saved' : ''}
                </p>
            </div>
            <Problem text={offline} />
        </form>
    );
}
