import { usePage } from '@inertiajs/react';
import { useEffect, useEffectEvent } from 'react';
import type { KeyboardEvent, RefObject } from 'react';
import { flushSync } from 'react-dom';

import { cancelDictation, startDictation, takeWords, useDictation } from '@/lib/dictation';
import type { MessageForm } from '@/lib/message';
import { insertWords } from '@/lib/speech';
import type { SharedProps } from '@/lib/types';

/** Lets someone speak a message instead of typing it. */
export function useSpeaking(
    chat: string,
    message: MessageForm,
    box: RefObject<HTMLTextAreaElement | null>,
) {
    const { voice } = usePage<SharedProps>().props;
    const dictation = useDictation();
    const isHere = dictation?.chat === chat;

    const onWords = useEffectEvent((words: string) => {
        const field = box.current;
        // A box nobody has been in yet has its cursor at the start...
        const isPlaced = field !== null && field.selectionEnd > 0;
        const { text, cursor } = insertWords(
            message.text,
            words,
            isPlaced ? field.selectionStart : undefined,
            isPlaced ? field.selectionEnd : undefined,
        );

        // Once React has put the new text in the box...
        flushSync(() => message.write(text, cursor));
        field?.setSelectionRange(cursor, cursor);

        if (voice?.sends_at_once) {
            message.send();
        } else if (!matchMedia('(pointer: coarse)').matches) {
            // On a phone this would bring up the keyboard...
            field?.focus();
        }
    });

    useEffect(() => takeWords(chat, (words) => onWords(words)), [chat]);

    const isListening = isHere && ['asking', 'recording', 'writing'].includes(dictation.step);

    return {
        dictation: isHere ? dictation : undefined,
        /** What they're saying belongs in it too, so it isn't sent before that's there. */
        message: isListening ? { ...message, canSend: false, send: () => {} } : message,
        /** Returns whether the key was for this. */
        onEscape: ({ key, nativeEvent }: KeyboardEvent) => {
            const isIt = isListening && key === 'Escape' && !nativeEvent.isComposing;

            if (isIt) {
                cancelDictation();
            }

            return isIt;
        },
        /** Missing if they turned it off. */
        start: voice && voice.listens !== 'off' ? () => startDictation(chat, voice) : undefined,
    };
}
