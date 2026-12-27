import { useState } from 'react';

import { linesOf } from '@/lib/activity';
import type { Line } from '@/lib/activity';
import { useFolding } from '@/lib/folding';
import type { Card, Entry, PullRequest, Work } from '@/lib/types';

interface Parts {
    cards: Card[];
    runs: Record<string, Work>;
    gapsBefore?: ReadonlySet<string>;
    pulls?: PullRequest[];
}

interface Lines {
    lines: Line[];
    /** Called when someone looks into a call, so it isn't folded away under them. */
    keep: (key: string) => void;
    toggle: (runId: number, isOpen: boolean) => void;
}

/** The lines of a chat, with what its owner folded and unfolded. */
export function useLines(entries: Entry[], parts: Parts): Lines {
    const [folds] = useFolding();
    const [opened, setOpened] = useState<ReadonlySet<number>>(new Set());
    const [kept, setKept] = useState<ReadonlySet<string>>(new Set());

    return {
        lines: linesOf(entries, { ...parts, folds, opened, kept }),
        keep: (key) => setKept((keys) => new Set([...keys, key])),
        toggle: (runId, isOpen) => {
            setOpened((ids) => {
                const others = [...ids].filter((id) => id !== runId);

                return new Set(isOpen ? others : [...others, runId]);
            });

            // Folding it puts away what someone looked into as well...
            if (isOpen) {
                setKept((keys) => new Set([...keys].filter((key) => !key.startsWith(`${runId}/`))));
            }
        },
    };
}
