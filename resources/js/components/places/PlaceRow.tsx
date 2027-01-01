import { useForm } from '@inertiajs/react';
import { useRef, useState } from 'react';

import KeyForm from '@/components/places/KeyForm';
import PlaceActions from '@/components/places/PlaceActions';
import type { Task } from '@/components/places/PlaceActions';
import { Badge } from '@/components/ui/badge';
import { Spinner } from '@/components/ui/spinner';
import { countComputers, filesText, keyText, PLACES } from '@/lib/places';
import type { PlaceCard } from '@/lib/types';

interface Props {
    card: PlaceCard;
    /** Where nanos have their computers now. */
    current: PlaceCard;
}

const DONE: Record<Task, string> = {
    switch: '',
    test: 'It works. A test computer started, ran a command and was removed.',
    bring: '',
    clear: 'The old computers are gone.',
    disconnect: '',
};

/** One place for computers, with what its owner can do to it. */
export default function PlaceRow({ card, current }: Props) {
    const [editing, setEditing] = useState(false);
    const [task, setTask] = useState<Task | null>(null);
    const heading = useRef<HTMLHeadingElement>(null);
    const form = useForm({ place: card.place });
    const url = `/settings/computers/${card.place}`;
    const problem = form.errors.place ?? card.problem;
    const left = !card.chosen && card.computers > 0;

    function start(next: Task) {
        const options = {
            preserveScroll: true,
            preserveState: true,
            // The button that was pressed may be gone, and focus with it...
            onSuccess: () => {
                if (next !== 'test') {
                    heading.current?.focus();
                }
            },
        };
        setTask(next);

        if (next === 'switch') {
            form.put('/settings/computers', options);
        } else if (next === 'test') {
            form.post(`${url}/test`, options);
        } else if (next === 'bring') {
            form.post(`${url}/files`, options);
        } else {
            form.delete(next === 'clear' ? url : `${url}/key`, options);
        }
    }

    function closeForm() {
        setEditing(false);
        heading.current?.focus();
    }

    return (
        <li className="flex flex-col gap-3 rounded-xl border p-4">
            <div>
                <div className="flex flex-wrap items-center gap-2">
                    <h3 ref={heading} tabIndex={-1} className="text-body font-medium outline-none">
                        {card.name}
                    </h3>
                    {card.chosen && <Badge variant="secondary">In use</Badge>}
                </div>
                <p className="mt-1 text-body-sm text-muted-foreground">
                    {PLACES[card.place].about}
                </p>
                {card.needs_key && (
                    <p
                        role="status"
                        className="mt-1 flex items-center gap-2 text-body-sm text-muted-foreground empty:hidden"
                    >
                        {card.setting_up && <Spinner aria-hidden className="shrink-0" />}
                        {keyText(card)}
                    </p>
                )}
                {left && (
                    <p className="mt-1 text-body-sm">
                        {countComputers(card.computers)} from before, with files, still here.{' '}
                        {filesText(card)}
                    </p>
                )}
            </div>
            {editing ? (
                <KeyForm card={card} onClose={closeForm} />
            ) : (
                <PlaceActions
                    card={card}
                    current={current}
                    busy={form.processing ? task : null}
                    onStart={start}
                    onEdit={() => setEditing(true)}
                />
            )}
            <p
                role="status"
                className={`text-body-sm empty:hidden ${problem && !form.processing ? 'text-destructive' : 'text-muted-foreground'}`}
            >
                {status(form.processing, task, problem, form.wasSuccessful)}
            </p>
        </li>
    );
}

function status(busy: boolean, task: Task | null, problem: string | null, done: boolean): string {
    if (busy) {
        return task === 'test' ? 'Starting a test computer. This can take a few minutes.' : '';
    }

    return problem ?? (done && task ? DONE[task] : '');
}
