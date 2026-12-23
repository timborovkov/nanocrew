import { Form, Head, usePage } from '@inertiajs/react';

import Field from '@/components/Field';
import Invites from '@/components/spaces/Invites';
import People from '@/components/spaces/People';
import WayOut from '@/components/spaces/WayOut';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import type { OpenInvite, SharedProps, Space as SpaceCard, SpacePerson } from '@/lib/types';

interface Props {
    members: SpacePerson[];
    /** Only for owners. */
    invites: OpenInvite[] | null;
    can_send: boolean;
}

export default function Space({ members, invites, can_send }: Props) {
    const { space, spaces } = usePage<SharedProps>().props;

    return (
        // What someone typed or copied in one space means nothing in the next...
        <div key={space.id} className="space-y-8">
            <Head title="Space" />
            <div>
                <h2 className="mb-1 text-heading3 font-medium break-words">{space.name}</h2>
                <p className="text-body text-muted-foreground">
                    Everyone here can use its nanos, read their chats, and change their memory and
                    files. Each person’s keys, connected apps and approvals stay their own.
                </p>
            </div>
            {space.role === 'owner' && <Rename space={space} />}
            <People space={space} members={members} />
            {invites && <Invites space={space} invites={invites} canSend={can_send} />}
            <WayOut space={space} members={members} hasOthers={spaces.length > 1} />
        </div>
    );
}

function Rename({ space }: { space: SpaceCard }) {
    return (
        <Form
            key={space.name}
            action={`/spaces/${space.id}`}
            method="patch"
            options={{ preserveScroll: true }}
            className="space-y-3"
        >
            {({ errors, processing, isDirty }) => (
                <>
                    <Field label="Name" error={errors.name}>
                        {(control) => (
                            <Input
                                {...control}
                                name="name"
                                defaultValue={space.name}
                                maxLength={60}
                                autoComplete="off"
                                required
                            />
                        )}
                    </Field>
                    <Button
                        type="submit"
                        variant="secondary"
                        size="sm"
                        disabled={processing || !isDirty}
                    >
                        Rename
                    </Button>
                </>
            )}
        </Form>
    );
}
