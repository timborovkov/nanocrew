import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import NanoChoice from '@/components/connections/NanoChoice';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import type { Workplace } from '@/lib/coding';
import { ifOffline } from '@/lib/saves';

interface Props {
    /** Nothing for a new one. */
    workplace?: Workplace;
    onClose: () => void;
}

/** Adds a workplace, or changes one. */
export default function WorkplaceDialog({ workplace, onClose }: Props) {
    return (
        <Dialog open onOpenChange={(open) => !open && onClose()}>
            <DialogContent size="md">
                <DialogHeader>
                    <DialogTitle>{workplace ? 'Change workplace' : 'New workplace'}</DialogTitle>
                    <DialogDescription>
                        Claude Code gets a copy of the repository for each task, with a branch of
                        its own.
                    </DialogDescription>
                </DialogHeader>
                <WorkplaceForm workplace={workplace} onSaved={onClose} />
            </DialogContent>
        </Dialog>
    );
}

function WorkplaceForm({ workplace, onSaved }: { workplace?: Workplace; onSaved: () => void }) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, post, put, processing, errors } = useForm({
        name: workplace?.name ?? '',
        repository: workplace?.repository ?? '',
        branch: workplace?.branch ?? '',
        note: workplace?.note ?? '',
        all_nanos: workplace?.all_nanos ?? false,
        nano_ids: workplace?.nano_ids ?? [],
        asks: workplace?.asks ?? true,
    });

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);

        const options = { preserveScroll: true, ...ifOffline(setOffline), onSuccess: onSaved };

        if (workplace) {
            put(`/settings/coding/workplaces/${workplace.id}`, options);
        } else {
            post('/settings/coding/workplaces', options);
        }
    }

    return (
        <form onSubmit={save} className="space-y-4">
            <Field label="Name" hint="What you and your nanos call it." error={errors.name}>
                {(control) => (
                    <Input
                        {...control}
                        value={data.name}
                        autoComplete="off"
                        placeholder="Web shop"
                        maxLength={80}
                        required
                        onChange={(event) => setData('name', event.target.value)}
                    />
                )}
            </Field>
            <Field label="Repository on GitHub" error={errors.repository}>
                {(control) => (
                    <Input
                        {...control}
                        value={data.repository}
                        autoComplete="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        placeholder="mara/shop"
                        maxLength={300}
                        required
                        onChange={(event) => setData('repository', event.target.value)}
                    />
                )}
            </Field>
            <Field
                label="Branch to start from (optional)"
                hint="Leave it empty for the repository’s default."
                error={errors.branch}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={data.branch}
                        autoComplete="off"
                        autoCapitalize="none"
                        spellCheck={false}
                        maxLength={200}
                        onChange={(event) => setData('branch', event.target.value)}
                    />
                )}
            </Field>
            <Field
                label="What nanos should know (optional)"
                hint="What’s in it, and when to use it."
                error={errors.note}
            >
                {(control) => (
                    <Textarea
                        {...control}
                        value={data.note}
                        maxLength={500}
                        onChange={(event) => setData('note', event.target.value)}
                    />
                )}
            </Field>
            <fieldset className="space-y-2">
                <legend className="mb-2 text-body font-medium">Who may use it</legend>
                <NanoChoice
                    access={{ all_nanos: data.all_nanos, nano_ids: data.nano_ids }}
                    onChange={(access) => setData({ ...data, ...access })}
                />
            </fieldset>
            <SwitchField
                label="Ask me each time"
                hint="You see each task and say yes before Claude Code starts, in every mode."
                checked={data.asks}
                onChange={(asks) => setData('asks', asks)}
            />
            <Problem text={offline} />
            <DialogFooter>
                <Button type="submit" disabled={processing}>
                    Save
                </Button>
            </DialogFooter>
        </form>
    );
}
