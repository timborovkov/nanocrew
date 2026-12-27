import { Form, Head, usePage } from '@inertiajs/react';

import Setting from '@/components/settings/Setting';
import Intro from '@/components/settings/Intro';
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
        <div key={space.id}>
            <Head title="Name and people" />
            <Intro>
                Everyone in{' '}
                <strong className="font-medium wrap-anywhere text-foreground">{space.name}</strong>{' '}
                can use its nanos, read their chats, and change their memory and files. Each
                person’s keys, connected apps and approvals stay their own.
            </Intro>
            {space.role === 'owner' && <Rename space={space} />}
            <People space={space} members={members} />
            {invites && <Invites space={space} invites={invites} canSend={can_send} />}
            <WayOut space={space} members={members} hasOthers={spaces.length > 1} />
        </div>
    );
}

function Rename({ space }: { space: SpaceCard }) {
    return (
        <Setting id="space-name" title="Name">
            <Form
                key={space.name}
                action={`/spaces/${space.id}`}
                method="patch"
                options={{ preserveScroll: true }}
                className="space-y-3"
            >
                {({ errors, processing, isDirty }) => (
                    <>
                        <Field label="What this space is called" error={errors.name}>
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
        </Setting>
    );
}
