import type { RefObject } from 'react';
import { flushSync } from 'react-dom';

import { useWords, writeIn } from '@/lib/message';
import { canFill, shownSuggestion, suggestionsFor } from '@/lib/suggestions';
import { cn } from '@/lib/utils';
import { useVoiceChat } from '@/lib/voice-chat';

interface Props {
    role: string;
    /** The chat's address, such as `/nanos/1`. */
    chat: string;
    box: RefObject<HTMLTextAreaElement | null>;
}

/** First messages for a new nano. Picking one only writes it, so it can be changed before it's sent. */
export default function Suggestions({ role, chat, box }: Props) {
    const words = useWords(chat);
    const talk = useVoiceChat(chat);
    const suggestions = suggestionsFor(role);

    function fill(text: string) {
        flushSync(() => writeIn(chat, text, text.length));
        box.current?.focus();
        box.current?.setSelectionRange(text.length, text.length);
    }

    if (talk) {
        return null;
    }

    return (
        <ul
            aria-label="Ideas for a first message"
            // They keep their room while someone writes, so nothing jumps...
            className={cn('mt-3 w-full space-y-2', !canFill(words, suggestions) && 'invisible')}
        >
            {suggestions.map((text) => (
                <li key={text}>
                    <button
                        type="button"
                        className="w-full rounded-xl bg-card px-4 py-2.5 text-left text-body outline-none transition-colors hover:bg-accent focus-visible:ring-3 focus-visible:ring-ring/50"
                        onClick={() => fill(text)}
                    >
                        {shownSuggestion(text)}
                    </button>
                </li>
            ))}
        </ul>
    );
}
