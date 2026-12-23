import { router, useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Field from '@/components/Field';
import MemberPicker from '@/components/groups/MemberPicker';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { isBusy, reseat, seatedAfter } from '@/lib/groups';
import type { Group, GroupChat, SharedProps } from '@/lib/types';

interface Props {
    group: Group;
    chat: GroupChat;
}

export default function GroupSettings({ group, chat }: Props) {
    const { mayDelete } = usePage<{ mayDelete: boolean }>().props;

    return (
        <div className="divide-y">
            <Details group={group} members={chat.members} />
            {mayDelete && <Removal group={group} busy={isBusy(chat)} />}
        </div>
    );
}

interface Edits {
    /** Nothing, until they type. */
    name: string | null;
    nanos: { join: number[]; leave: number[] };
}

const NO_EDITS: Edits = { name: null, nanos: { join: [], leave: [] } };

/** Its name and members. Only edits are kept and sent, so a change made elsewhere isn't undone. */
function Details({ group, members }: { group: Group; members: GroupChat['members'] }) {
    const { crew } = usePage<SharedProps>().props;
    const form = useForm<Edits>(NO_EDITS);
    const edits = form.data;
    const seated = members.map((member) => member.id);
    const chosen = seatedAfter(
        seated,
        crew.map((nano) => nano.id),
        edits.nanos,
    );
    const nanos = reseat(seated, chosen);
    const changes = {
        ...(edits.name !== null && edits.name !== group.name && { name: edits.name }),
        // A group can shrink below what anyone may pick, and still get another name...
        ...(nanos.join.length + nanos.leave.length > 0 && { nanos }),
    };

    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform(() => changes);
        form.patch(`/groups/${group.id}`, {
            preserveScroll: true,
            preserveState: true,
            // What they changed again while it was saved stays...
            onSuccess: () =>
                form.setData((now) => ({
                    name: now.name === edits.name ? NO_EDITS.name : now.name,
                    nanos: now.nanos === edits.nanos ? NO_EDITS.nanos : now.nanos,
                })),
        });
    }

    return (
        <form autoComplete="off" onSubmit={submit} className="space-y-4 p-4">
            <Field label="Name" error={form.errors.name}>
                {(control) => (
                    <Input
                        {...control}
                        required
                        maxLength={60}
                        value={edits.name ?? group.name}
                        onChange={(event) => form.setData('name', event.target.value)}
                    />
                )}
            </Field>
            <MemberPicker
                // An archived member can stay, but can't come back once it's out...
                nanos={[...crew, ...members.filter((member) => member.archived)]}
                selected={chosen}
                onChange={(wanted) => form.setData('nanos', reseat(seated, wanted))}
                error={form.errors.nanos}
            />
            <Button
                type="submit"
                className="w-full"
                disabled={form.processing || Object.keys(changes).length === 0}
            >
                Save
            </Button>
        </form>
    );
}

function Removal({ group, busy }: { group: Group; busy: boolean }) {
    const { isShared } = usePage<{ isShared: boolean }>().props;
    const [wasBusy, setWasBusy] = useState(false);

    function remove() {
        setWasBusy(false);
        router.delete(`/groups/${group.id}`, {
            onHttpException: ({ status }) => {
                const isRefusal = status === 409;
                setWasBusy(isRefusal);

                return !isRefusal;
            },
        });
    }

    return (
        <div className="space-y-3 p-4">
            <p className="text-body-sm text-muted-foreground">
                Its nanos stay, with their own chats and memory.
            </p>
            <ConfirmButton
                label="Delete group"
                title={`Delete ${group.name}?`}
                action="Delete group"
                onConfirm={remove}
            >
                Everything said in this group is lost{isShared && ', for everyone in the space'}.
            </ConfirmButton>
            {wasBusy && busy && (
                <Problem text="Someone is still working here. Stop the group first." />
            )}
        </div>
    );
}
