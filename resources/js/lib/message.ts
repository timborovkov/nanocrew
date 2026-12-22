import { useForm } from '@inertiajs/react';
import { useRef, useState } from 'react';

import { choose, pick, release, shrink } from '@/lib/files';
import type { Picked } from '@/lib/files';

/** The message being written, and the files that go with it. */
export interface MessageForm {
    text: string;
    picks: Picked[];
    /** Why files were left out, or why the last send failed. */
    problem?: string;
    canSend: boolean;
    write: (text: string) => void;
    add: (files: File[]) => void;
    remove: (pick: Picked) => void;
    send: () => void;
}

export function useMessage(nanoId: number, onSent: () => void): MessageForm {
    const form = useForm<{ message: string; files: File[] }>({ message: '', files: [] });
    const [picks, setPicks] = useState<Picked[]>([]);
    // Shrinking takes a moment, and files can be added or removed meanwhile...
    const latest = useRef<Picked[]>([]);
    const [left, setLeft] = useState<string>();
    const [shrinking, setShrinking] = useState(false);

    const empty = form.data.message.trim() === '' && picks.length === 0;
    const canSend = !empty && !form.processing && !shrinking;

    function keep(next: Picked[]) {
        latest.current = next;
        setPicks(next);
    }

    async function add(files: File[]) {
        setShrinking(true);

        // Shrink first, because a photo over the limit may fit afterwards...
        const smaller = await Promise.all(files.map(shrink));

        const chosen = choose(smaller, latest.current.length);

        setLeft(chosen.problem);
        keep([...latest.current, ...chosen.files.map(pick)]);
        setShrinking(false);
    }

    function remove(removed: Picked) {
        release(removed);
        setLeft(undefined);
        keep(latest.current.filter(({ id }) => id !== removed.id));
    }

    function send() {
        if (!canSend) {
            return;
        }

        // The server expects a real upload in `files`, so leave it out when there is none...
        form.transform(({ message }) =>
            picks.length > 0 ? { message, files: picks.map(({ file }) => file) } : { message },
        );
        form.post(`/nanos/${nanoId}/messages`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => {
                picks.forEach(release);
                keep([]);
                setLeft(undefined);
                form.setData('message', '');
                onSent();
            },
        });
    }

    return {
        text: form.data.message,
        picks,
        problem: left ?? form.errors.message ?? form.errors.files,
        canSend,
        write: (text) => form.setData('message', text),
        add: (files) => void add(files),
        remove,
        send,
    };
}
