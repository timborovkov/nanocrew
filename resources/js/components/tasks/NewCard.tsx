import { useState } from 'react';
import type { FormEvent } from 'react';

import { STATUSES } from '@/lib/tasks';
import type { TaskStatus } from '@/lib/tasks';

interface Props {
    status: TaskStatus;
    onAdd: (title: string, status: TaskStatus) => void;
    onClose: () => void;
}

/** An empty card. Enter adds it and leaves the next one open. */
export default function NewCard({ status, onAdd, onClose }: Props) {
    const [title, setTitle] = useState('');

    function add(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        if (title.trim()) {
            onAdd(title.trim(), status);
            setTitle('');
        }
    }

    return (
        <form
            onSubmit={add}
            className="rounded-lg bg-popover p-3 shadow-sm ring-1 ring-ring/60 dark:bg-muted"
        >
            <textarea
                // Opened by a click on this very spot, to be typed in...
                ref={(element) => element?.focus()}
                aria-label={`New task in ${STATUSES[status]}`}
                placeholder="What needs doing?"
                dir="auto"
                rows={2}
                maxLength={200}
                enterKeyHint="done"
                className="block field-sizing-content min-h-10 w-full resize-none bg-transparent text-base outline-none placeholder:text-muted-foreground md:text-body"
                value={title}
                onChange={(event) => setTitle(event.target.value)}
                onBlur={() => title.trim() === '' && onClose()}
                onKeyDown={(event) => {
                    if (event.key === 'Escape') {
                        onClose();
                    }

                    if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
                        event.preventDefault();
                        event.currentTarget.form?.requestSubmit();
                    }
                }}
            />
        </form>
    );
}
