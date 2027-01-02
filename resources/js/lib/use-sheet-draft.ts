import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { orSay } from '@/lib/saves';
import { draftAfter, DRAFTS } from '@/lib/sheets';
import type { Book, Draft, Editing } from '@/lib/sheets';

/** What someone changed. It's only saved once they say so, all together as one version. */
export function useSheetDraft(editing: Editing | undefined) {
    const [draft, setDraft] = useState(() => editing && DRAFTS.get(editing.page));
    const [isSaving, setSaving] = useState(false);
    const [problem, setProblem] = useState<string>();
    const isWaiting = draft !== undefined;

    useEffect(() => {
        if (!isWaiting) {
            return;
        }

        const askFirst = (event: BeforeUnloadEvent) => event.preventDefault();
        window.addEventListener('beforeunload', askFirst);

        return () => window.removeEventListener('beforeunload', askFirst);
    }, [isWaiting]);

    function keep(next: Draft | undefined) {
        if (editing && next) {
            DRAFTS.set(editing.page, next);
        } else if (editing) {
            DRAFTS.delete(editing.page);
        }

        setDraft(next);
        setProblem(undefined);
    }

    function change(book: Book) {
        if (editing) {
            keep({ revision: draft?.revision ?? editing.revision, book });
        }
    }

    function save() {
        if (!editing || !draft) {
            return;
        }

        const sent = draft;
        setSaving(true);
        router.put(
            editing.address ?? `/pages/${editing.page}/sheet`,
            { revision: sent.revision, source: JSON.stringify(sent.book) },
            {
                ...orSay(setProblem),
                preserveState: true,
                preserveScroll: true,
                onSuccess: () => keep(draftAfter(sent, DRAFTS.get(editing.page))),
                onError: ({ source }) => setProblem(source),
                onFinish: () => setSaving(false),
            },
        );
    }

    return {
        // An older version shows as it was...
        draft: editing && draft,
        isStale: draft !== undefined && !isSaving && draft.revision !== editing?.revision,
        change,
        discard: () => keep(undefined),
        save,
        isSaving,
        problem,
    };
}
