import { useState } from 'react';

import { spoken } from '@/lib/announce';
import type { Answer } from '@/lib/announce';

interface Props {
    /** The last thing a nano said, once it's saved. */
    newest: Answer | undefined;
    /** Whether that's its answer, and not a step on the way to one. */
    isDone: boolean;
}

/** The last answer, and what was said about it. */
interface Heard {
    key: string | undefined;
    words?: string;
}

/** Tells a screen reader what a nano answered while the chat is open. */
export default function Announced({ newest, isDone }: Props) {
    // What was there when they opened the chat isn't news...
    const [heard, setHeard] = useState<Heard>(() => ({ key: newest?.key }));

    if (isDone && newest && newest.key !== heard.key) {
        setHeard({ key: newest.key, words: spoken(newest) });
    }

    return (
        <p role="status" className="sr-only">
            {heard.words}
        </p>
    );
}
