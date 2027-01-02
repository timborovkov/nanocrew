import { usePage } from '@inertiajs/react';

import type { Nano, OpenedSideChat } from '@/lib/types';

interface Props {
    nano: Nano;
    /** None in the main chat, which needs no words about it. */
    sideChat: OpenedSideChat | null | undefined;
}

/** What a nano knows in a chat beside its main one, and who else gets to see it. */
export default function AboutSideChat({ nano, sideChat }: Props) {
    const { isShared } = usePage<{ isShared?: boolean }>().props;

    if (!sideChat || nano.archived_at) {
        return null;
    }

    return (
        <span className="mt-3 block text-body-sm">
            {nano.name} has its memory, its files and its apps here too. It doesn’t see what was
            said in its other chats.{' '}
            {isShared
                ? 'Everyone in this space can read this chat.'
                : 'Only you can see this chat.'}
        </span>
    );
}
