import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
    DialogTrigger,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { ifOffline } from '@/lib/saves';
import { UNCLEAR, readLimit } from '@/lib/spending';

export default function LimitDialog({ limit }: { limit: number | null }) {
    const [open, setOpen] = useState(false);
    const saved = limit?.toString() ?? '';
    const form = useForm({ limit: saved });

    function change(next: boolean) {
        setOpen(next);
        form.setData('limit', saved);
        form.clearErrors();
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        const typed = readLimit(form.data.limit);

        if (typed === undefined) {
            form.setError('limit', UNCLEAR);

            return;
        }

        form.transform(() => ({ limit: typed }));
        form.put('/settings/spending-limit', {
            preserveScroll: true,
            preserveState: true,
            ...ifOffline((reason) => form.setError('limit', reason)),
            onSuccess: () => setOpen(false),
        });
    }

    return (
        <Dialog open={open} onOpenChange={change}>
            <DialogTrigger render={<Button variant="outline" size="sm" />}>
                {limit === null ? 'Set a limit' : 'Change limit'}
            </DialogTrigger>
            <DialogContent>
                <form onSubmit={submit} className="space-y-4">
                    <DialogHeader>
                        <DialogTitle>Spending limit</DialogTitle>
                        <DialogDescription>
                            When your nanos reach it, they stop until the next month or until you
                            raise it. An answer that’s under way still counts, so it can end up a
                            little over. A ChatGPT plan and models without a known price don’t
                            count.
                        </DialogDescription>
                    </DialogHeader>
                    <Field
                        label="Most to spend in a month, in dollars"
                        hint="For all your nanos together. Leave it empty for no limit. Months are in UTC."
                        error={form.errors.limit}
                    >
                        {(control) => (
                            <Input
                                {...control}
                                inputMode="decimal"
                                autoComplete="off"
                                placeholder="No limit"
                                value={form.data.limit}
                                onChange={(event) => form.setData('limit', event.target.value)}
                            />
                        )}
                    </Field>
                    <DialogFooter>
                        <Button type="button" variant="ghost" onClick={() => change(false)}>
                            Cancel
                        </Button>
                        <Button type="submit" disabled={form.processing}>
                            Save
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
