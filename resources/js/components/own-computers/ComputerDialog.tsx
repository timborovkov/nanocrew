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
import type { OwnComputer } from '@/lib/own-computers';
import { ifOffline } from '@/lib/saves';

interface Props {
    computer: OwnComputer;
    onClose: () => void;
}

/** Says who may use a computer, and how. */
export default function ComputerDialog({ computer, onClose }: Props) {
    return (
        <Dialog open onOpenChange={(open) => !open && onClose()}>
            <DialogContent size="md">
                <DialogHeader>
                    <DialogTitle>{computer.name}</DialogTitle>
                    <DialogDescription>
                        Pick only nanos that need it. What they run there can read, change and send
                        everything you can.
                    </DialogDescription>
                </DialogHeader>
                <ComputerForm computer={computer} onSaved={onClose} />
            </DialogContent>
        </Dialog>
    );
}

function ComputerForm({ computer, onSaved }: { computer: OwnComputer; onSaved: () => void }) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, put, processing, errors } = useForm({
        name: computer.name,
        note: computer.note,
        all_nanos: computer.all_nanos,
        nano_ids: computer.nano_ids,
        asks: computer.asks,
    });

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        put(`/settings/my-computers/${computer.id}`, {
            preserveScroll: true,
            ...ifOffline(setOffline),
            onSuccess: onSaved,
        });
    }

    return (
        <form onSubmit={save} className="space-y-4">
            <Field label="Name" hint="What you and your nanos call it." error={errors.name}>
                {(control) => (
                    <Input
                        {...control}
                        value={data.name}
                        autoComplete="off"
                        maxLength={80}
                        required
                        onChange={(event) => setData('name', event.target.value)}
                    />
                )}
            </Field>
            <Field
                label="What nanos should know (optional)"
                hint="What it’s for, and where things are."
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
                label="Ask me before each command"
                hint={
                    data.asks
                        ? 'You see each command and say yes before it runs, in every mode.'
                        : 'A model checks each command, and asks you about what’s risky or unclear. It can be wrong. Nanos on “Ask first” still ask you, and so does work that a mail, a webhook or GitHub started.'
                }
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
