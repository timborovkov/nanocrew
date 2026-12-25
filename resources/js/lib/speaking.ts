import { usePage } from '@inertiajs/react';
import { useEffect, useEffectEvent, useRef } from 'react';
import type { RefObject } from 'react';
import { flushSync } from 'react-dom';

import {
    cancelDictation,
    isDictating,
    startDictation,
    takeWords,
    useDictation,
} from '@/lib/dictation';
import { changeDraft, readDraft } from '@/lib/drafts';
import type { MessageDraft } from '@/lib/drafts';
import type { MessageForm } from '@/lib/message';
import { insertWords } from '@/lib/speech';
import type { SharedProps } from '@/lib/types';

/** Lets someone speak a message instead of typing it. */
export function useSpeaking(
    chat: string,
    name: string,
    message: MessageForm,
    box: RefObject<HTMLTextAreaElement | null>,
) {
    const { voice, userId } = usePage<SharedProps>().props;
    const dictation = useDictation();
    const isHere = dictation?.chat === chat;
    const hasCursor = useRef(false);

    const onWords = useEffectEvent((words: string) => {
        const field = box.current;
        // A box nobody has been in yet has its cursor at the start...
        const isPlaced = field !== null && hasCursor.current;
        const { text, cursor } = insertWords(
            message.text,
            words,
            isPlaced ? field.selectionStart : undefined,
            isPlaced ? field.selectionEnd : undefined,
        );

        // Once React has put the new text in the box...
        flushSync(() => message.write(text, cursor));
        field?.setSelectionRange(cursor, cursor);

        const problem = voice?.sends_at_once ? whyNotYet(readDraft(chat)) : undefined;

        if (problem) {
            changeDraft(chat, () => ({ problem }));
        } else if (voice?.sends_at_once) {
            message.send();
        }

        focusOnComputer(field);
    });

    useEffect(() => takeWords(chat, (words) => onWords(words)), [chat]);

    useEffect(() => {
        const field = box.current;
        const place = () => {
            hasCursor.current = true;
        };

        hasCursor.current = field !== null && field === document.activeElement;
        field?.addEventListener('focus', place);

        return () => field?.removeEventListener('focus', place);
    }, [box, chat]);

    const isListening = isHere && ['asking', 'recording', 'writing'].includes(dictation.step);

    function cancel() {
        cancelDictation();
        // The button they pressed is gone...
        focusOnComputer(box.current);
    }

    const onEscape = useEffectEvent((event: KeyboardEvent) => {
        // A list, a menu or a dialog takes it first...
        if (
            event.key === 'Escape' &&
            !event.isComposing &&
            !event.defaultPrevented &&
            !(event.target instanceof Element && event.target.closest('[role=dialog], [role=menu]'))
        ) {
            event.preventDefault();
            cancel();
        }
    });

    useEffect(() => {
        if (!isListening) {
            return;
        }

        // Wherever the focus is, because on a phone or after a click it isn't in the box...
        const listener = (event: KeyboardEvent) => onEscape(event);
        document.addEventListener('keydown', listener);

        return () => document.removeEventListener('keydown', listener);
    }, [isListening]);

    return {
        dictation: isHere ? dictation : undefined,
        /** Who gets what they said in another chat, while it's still being written down. */
        elsewhere: !isHere && dictation?.step === 'writing' ? dictation.name : undefined,
        /** Whether a new one would cost them what they said before. */
        isBusy: isDictating(),
        isListening,
        cancel,
        /** What they're saying belongs in it too, so it isn't sent before that's there. */
        message: isListening ? { ...message, canSend: false, send: () => {} } : message,
        /** Missing if they turned it off. */
        start:
            voice && userId && voice.listens !== 'off'
                ? () => startDictation({ chat, name, person: userId }, voice)
                : undefined,
    };
}

/** On a phone this would bring up the keyboard. */
function focusOnComputer(field: HTMLElement | null): void {
    if (!matchMedia('(pointer: coarse)').matches) {
        field?.focus();
    }
}

/** Why words that should be sent right away have to wait. */
export function whyNotYet({
    sending,
    preparing,
}: Pick<MessageDraft, 'sending' | 'preparing'>): string | undefined {
    if (sending) {
        return 'Your last message is still on its way, so this one wasn’t sent yet.';
    }

    return preparing > 0 ? 'Your files are still being added, so this wasn’t sent yet.' : undefined;
}
