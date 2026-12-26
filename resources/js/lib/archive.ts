import { router } from '@inertiajs/react';

import { NOT_SAVED, inBackground, inTurn } from '@/lib/saves';
import { hush, orToast, say } from '@/lib/toasts';
import type { Face, Nano, SharedProps } from '@/lib/types';

type Props = Pick<SharedProps, 'crew' | 'archived'> & { nano?: Nano };

/** What a page shows once a nano is set aside, before the server says so. */
export function withArchived({ crew, archived, nano }: Props, one: Face, at: string) {
    return {
        crew: crew.filter(({ id }) => id !== one.id),
        archived: archived.some(({ id }) => id === one.id) ? archived : [...archived, one],
        ...(nano?.id === one.id && { nano: { ...nano, archived_at: at } }),
    };
}

/** And once it's back. Only the server knows its place among the others, so there it follows. */
export function withRestored({ nano }: Props, one: Pick<Face, 'id'>) {
    return nano?.id === one.id ? { nano: { ...nano, archived_at: null } } : undefined;
}

/** Set a nano aside. `onBusy` hears it if the nano just started to work, because then it can't be. */
export function archive({ id, name, color, glyph, picture }: Face, onBusy: () => void): void {
    const one = { id, name, color, glyph, picture };

    say({ text: `Archived ${name}.`, offer: { label: 'Undo', onTake: () => restore(one) } });
    inTurn((done) =>
        router.post(
            `/nanos/${id}/archive`,
            {},
            {
                ...inBackground,
                ...orToast,
                optimistic: (props) =>
                    withArchived(props as unknown as Props, one, new Date().toISOString()),
                onHttpException: ({ status }) => {
                    if (status === 409) {
                        hush();
                        onBusy();
                    } else {
                        say({ text: NOT_SAVED, isProblem: true });
                    }

                    return false;
                },
                onFinish: done,
            },
        ),
    );
}

export function restore(one: Pick<Face, 'id'>): void {
    inTurn((done) =>
        router.delete(`/nanos/${one.id}/archive`, {
            ...inBackground,
            ...orToast,
            optimistic: (props) => withRestored(props as unknown as Props, one),
            onFinish: done,
        }),
    );
}
