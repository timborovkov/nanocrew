import { Form, router } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
    DialogTrigger,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { orSay } from '@/lib/saves';
import type { Space, SpacePerson } from '@/lib/types';

interface Props {
    space: Space;
    members: SpacePerson[];
    /** Whether they have another space to go to. */
    hasOthers: boolean;
}

/** Leaving a space, or deleting it for everyone. */
export default function WayOut({ space, members, hasOthers }: Props) {
    const [error, setError] = useState<string>();
    const you = members.find((member) => member.is_you);
    const owners = members.filter((member) => member.role === 'owner');
    const isLastOwner = space.role === 'owner' && owners.length === 1;

    return (
        <section aria-labelledby="way-out" className="space-y-3">
            <h3 id="way-out" className="text-body font-medium">
                {space.role === 'owner' ? 'Leave or delete' : 'Leave'}
            </h3>
            {isLastOwner && members.length > 1 && (
                <p className="text-body-sm text-muted-foreground">
                    You’re the only owner. Make someone else an owner before you leave.
                </p>
            )}
            {!hasOthers && isLastOwner && members.length === 1 && (
                <p className="text-body-sm text-muted-foreground">
                    This is your only space, so you can’t delete it. Make another one first.
                </p>
            )}
            <div className="flex flex-wrap gap-2">
                {you && !isLastOwner && (
                    <ConfirmButton
                        label="Leave space"
                        title={`Leave ${space.name}?`}
                        action="Leave space"
                        onConfirm={() =>
                            router.delete(`/members/${you.id}`, {
                                ...orSay(setError),
                                onError: (errors) => setError(errors.member),
                            })
                        }
                    >
                        Your messages and nanos stay here, and your routines are paused and pass to
                        an owner. A nano’s browser and tools stay signed in to your accounts, and
                        the others can still read any password you typed in a chat. Sign out there
                        or reset the nano’s computer first.
                    </ConfirmButton>
                )}
                {space.role === 'owner' && (hasOthers || members.length > 1) && (
                    <DeleteSpace space={space} />
                )}
            </div>
            {error && (
                <p role="alert" className="text-body-sm text-destructive">
                    {error}
                </p>
            )}
        </section>
    );
}

function DeleteSpace({ space }: { space: Space }) {
    return (
        <Dialog>
            <DialogTrigger render={<Button variant="destructive-secondary" />}>
                Delete space
            </DialogTrigger>
            <DialogContent>
                <DialogHeader>
                    <DialogTitle className="break-words">Delete {space.name}?</DialogTitle>
                    <DialogDescription>
                        Its nanos, chats, memory, files and routines are gone for everyone. This
                        can’t be undone.
                    </DialogDescription>
                </DialogHeader>
                <Form action={`/spaces/${space.id}`} method="delete" className="space-y-5">
                    {({ errors, processing }) => (
                        <>
                            <Field label={`Type “${space.name}” to confirm`} error={errors.name}>
                                {(control) => (
                                    <Input {...control} name="name" autoComplete="off" required />
                                )}
                            </Field>
                            <Button type="submit" variant="destructive" disabled={processing}>
                                Delete space
                            </Button>
                        </>
                    )}
                </Form>
            </DialogContent>
        </Dialog>
    );
}
