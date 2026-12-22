import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import NanoModel from '@/components/models/NanoModel';
import {
    AlertDialog,
    AlertDialogAction,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
    AlertDialogTrigger,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { Textarea } from '@/components/ui/textarea';
import type { Nano } from '@/lib/types';

export default function ProfilePanel({ nano }: { nano: Nano }) {
    // It can add to its memory while this is open, so start over from what it saved...
    return (
        <div className="space-y-8 p-4">
            <NanoModel nano={nano} />
            <ProfileForm key={nano.memory} nano={nano} />
            <DeleteNano nano={nano} />
        </div>
    );
}

function ProfileForm({ nano }: { nano: Nano }) {
    const { data, setData, put, processing, errors, recentlySuccessful } = useForm({
        name: nano.name,
        job: nano.job,
        memory: nano.memory,
        auto_approve: nano.auto_approve,
    });

    function submit(event: FormEvent) {
        event.preventDefault();
        put(`/nanos/${nano.id}`, { preserveScroll: true, preserveState: true });
    }

    return (
        <form onSubmit={submit} className="space-y-5">
            <Field label="Name" error={errors.name}>
                {(control) => (
                    <Input
                        {...control}
                        value={data.name}
                        maxLength={60}
                        required
                        onChange={(event) => setData('name', event.target.value)}
                    />
                )}
            </Field>
            <Field label="Job" error={errors.job}>
                {(control) => (
                    <Textarea
                        {...control}
                        value={data.job}
                        rows={4}
                        maxLength={4000}
                        required
                        onChange={(event) => setData('job', event.target.value)}
                    />
                )}
            </Field>
            <Field
                label="Memory"
                hint="It adds to this itself. Edit or clear anything."
                error={errors.memory}
            >
                {(control) => (
                    <Textarea
                        {...control}
                        value={data.memory}
                        rows={5}
                        maxLength={8000}
                        onChange={(event) => setData('memory', event.target.value)}
                    />
                )}
            </Field>
            <div className="flex items-center justify-between gap-4">
                <Label htmlFor="auto-approve">Use its computer without asking me</Label>
                <Switch
                    id="auto-approve"
                    checked={data.auto_approve}
                    onCheckedChange={(checked) => setData('auto_approve', checked)}
                />
            </div>
            <Button type="submit" disabled={processing}>
                {recentlySuccessful ? 'Saved' : 'Save'}
            </Button>
        </form>
    );
}

function DeleteNano({ nano }: { nano: Nano }) {
    return (
        <AlertDialog>
            <AlertDialogTrigger render={<Button variant="destructive-secondary" />}>
                Delete nano
            </AlertDialogTrigger>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle>Delete {nano.name}?</AlertDialogTitle>
                    <AlertDialogDescription>
                        This deletes its chat, its memory and all the files on its computer.
                    </AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction
                        variant="destructive"
                        onClick={() => router.delete(`/nanos/${nano.id}`)}
                    >
                        Delete nano
                    </AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
