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
import type { SavedBackup } from '@/lib/types';

/** Downloads a backup, after saying what's in it and asking for the password. */
export default function DownloadButton({ backup, date }: { backup: SavedBackup; date: string }) {
    const [open, setOpen] = useState(false);
    const form = useForm({ password: '' });
    const url = `/settings/backups/${encodeURIComponent(backup.name)}/download`;

    function change(next: boolean) {
        setOpen(next);
        form.reset();
        form.clearErrors();
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(url, {
            preserveScroll: true,
            preserveState: true,
            ...ifOffline((reason) => form.setError('password', reason)),
            onSuccess: () => {
                change(false);
                // The session may have it for a few minutes now, and the browser saves it...
                window.location.assign(url);
            },
        });
    }

    return (
        <Dialog open={open} onOpenChange={change}>
            <DialogTrigger render={<Button variant="secondary" size="sm" />}>
                Download
            </DialogTrigger>
            <DialogContent>
                <form onSubmit={submit} className="space-y-4">
                    <DialogHeader>
                        <DialogTitle>Download the backup of {date}</DialogTitle>
                        <DialogDescription>
                            Whoever has this file can read every saved key and everything written
                            here, by everyone on this install. It isn’t encrypted, so keep it where
                            nobody else can open it.
                            {!window.isSecureContext &&
                                ' This page isn’t open over HTTPS, so others on your network could read it on the way. Copy it from the server instead.'}
                        </DialogDescription>
                    </DialogHeader>
                    <Field label="Your password" error={form.errors.password}>
                        {(control) => (
                            <Input
                                {...control}
                                type="password"
                                autoComplete="current-password"
                                value={form.data.password}
                                required
                                onChange={(event) => form.setData('password', event.target.value)}
                            />
                        )}
                    </Field>
                    <DialogFooter>
                        <Button type="button" variant="ghost" onClick={() => change(false)}>
                            Cancel
                        </Button>
                        <Button type="submit" disabled={form.processing}>
                            Download
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
