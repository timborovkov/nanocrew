import { router } from '@inertiajs/react';
import { PlusIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import type { FormEvent, RefObject } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { formKey } from '@/lib/records';
import { inBackground, inTurn, orSay } from '@/lib/saves';
import { problemOf, TASK_PROPS } from '@/lib/tasks';

interface Props {
    space: number;
    /** Who does what's added here. */
    doer: string | undefined;
    input: RefObject<HTMLInputElement | null>;
    onAdded: (title: string) => void;
}

/** One line and Enter, and then the next one. */
export default function AddTask({ space, doer, input, onAdded }: Props) {
    const [title, setTitle] = useState('');
    const [problem, setProblem] = useState<string>();
    const failed = useRef<{ title: string; key: string }>(undefined);

    function add(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        const wanted = title.trim();

        if (!wanted) {
            input.current?.focus();

            return;
        }

        // The same key when it's tried again, so what got lost on the way back isn't added twice...
        const key = failed.current?.title === wanted ? failed.current.key : formKey();
        const giveBack = (reason: string | undefined, isAdded = false) => {
            setProblem(`${reason ?? ''} “${wanted}” wasn’t added.`.trim());
            // Unless they're on to the next one already...
            setTitle((now) => now || wanted);
            failed.current = isAdded ? undefined : { title: wanted, key };
        };

        setTitle('');
        setProblem(undefined);
        inTurn((done) =>
            router.post(
                `/spaces/${space}/tasks`,
                { title: wanted, key, doer },
                {
                    ...inBackground,
                    only: TASK_PROPS,
                    ...orSay(giveBack),
                    onSuccess: () => onAdded(wanted),
                    onError: (errors) => giveBack(problemOf(errors), 'added' in errors),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <form onSubmit={add} className="min-w-0 flex-1 basis-72 space-y-1.5">
            <div className="flex gap-2">
                <Input
                    ref={input}
                    aria-label="Add a task"
                    placeholder="Add a task"
                    autoComplete="off"
                    enterKeyHint="done"
                    maxLength={200}
                    value={title}
                    onChange={(event) => setTitle(event.target.value)}
                />
                <Button type="submit" size="icon" aria-label="Add">
                    <PlusIcon />
                </Button>
            </div>
            <Problem text={problem} />
        </form>
    );
}
