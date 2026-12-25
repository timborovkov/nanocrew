import { router } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import { cancelDictation, useDictation } from '@/lib/dictation';

/**
 * A line above everything while a recording waits in a chat that isn't open. Nothing else can be said
 * before it's dealt with, and its chat may be gone by now.
 */
export default function WaitingDictation() {
    const dictation = useDictation();

    return (
        <div role="status" className="shrink-0 print:hidden">
            {dictation?.canRetry && !dictation.isOpen && (
                <div className="flex items-center justify-center gap-3 border-b bg-card px-4 py-2 text-body-sm">
                    <p>What you said to {dictation.name} isn’t written down yet.</p>
                    <Button
                        variant="secondary"
                        size="sm"
                        onClick={() => router.visit(dictation.chat)}
                    >
                        Open chat
                    </Button>
                    <Button variant="ghost" size="sm" onClick={cancelDictation}>
                        Dismiss
                    </Button>
                </div>
            )}
        </div>
    );
}
