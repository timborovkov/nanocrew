import { useId, useState } from 'react';
import type { KeyboardEvent, RefObject, SyntheticEvent } from 'react';
import { flushSync } from 'react-dom';

import { choicesFor, fillMention, typedMention } from '@/lib/mentions';
import type { Choice } from '@/lib/mentions';
import type { MessageForm } from '@/lib/message';

/**
 * Offers names while someone types an `@` in a message. In a group, that decides who it goes to. In a
 * nano's own chat it's only words, which the nano knows what to do with.
 */
export function useMention(
    message: MessageForm,
    nanos: NonNullable<Choice['nano']>[],
    box: RefObject<HTMLTextAreaElement | null>,
    isGroup: boolean,
) {
    const id = useId();
    const [cursor, setCursor] = useState<number | null>(null);
    const [marked, setMarked] = useState(0);

    const typed =
        cursor === null || nanos.length === 0 ? undefined : typedMention(message.text, cursor);
    const choices = choicesFor(typed, nanos, isGroup);
    const active = Math.min(marked, choices.length - 1);
    const isOpen = choices.length > 0;

    function pick({ name, nano }: Choice) {
        if (!typed) {
            return;
        }

        const filled = fillMention(message.text, typed, name);

        const picked = isGroup && nano ? { id: nano.id, name, at: typed.at } : undefined;

        // Once React has put the new text in the box...
        flushSync(() => {
            message.write(filled.text, filled.cursor, picked);
            setCursor(null);
        });
        box.current?.focus();
        box.current?.setSelectionRange(filled.cursor, filled.cursor);
        setCursor(null);
    }

    /** Returns whether the key was for the list. */
    function onKeyDown(event: KeyboardEvent): boolean {
        const choice = choices[active];

        if (!choice || event.nativeEvent.isComposing || event.shiftKey) {
            return false;
        }

        const act = {
            ArrowDown: () => setMarked((active + 1) % choices.length),
            ArrowUp: () => setMarked((active + choices.length - 1) % choices.length),
            Enter: () => pick(choice),
            Tab: () => pick(choice),
            Escape: () => setCursor(null),
        }[event.key];

        if (!act) {
            return false;
        }

        event.preventDefault();
        act();

        return true;
    }

    return {
        isOpen,
        onKeyDown,
        list: { id, choices, active, onPick: pick },
        /** For the box, while the list is there. */
        control: isOpen && {
            'aria-expanded': true,
            'aria-controls': id,
            'aria-activedescendant': `${id}-${active}`,
        },
        close: () => setCursor(null),
        onSelect: ({ currentTarget }: SyntheticEvent<HTMLTextAreaElement>) => {
            const { selectionStart, selectionEnd, value } = currentTarget;
            // Without an `@` it doesn't matter where it is, and each key would draw the box twice...
            const mayMention = selectionStart === selectionEnd && value.includes('@');

            setCursor(mayMention ? selectionStart : null);
            setMarked(0);
        },
    };
}
