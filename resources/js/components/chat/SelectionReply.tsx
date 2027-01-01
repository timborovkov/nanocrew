import { ReplyIcon } from 'lucide-react';
import { useRef } from 'react';

import { Button } from '@/components/ui/button';
import { MAX_PART } from '@/lib/replies';
import { holds } from '@/lib/shown';
import { useSelected } from '@/lib/selection';

/** What the text is called that `MessageMenu` opens for a finger to select in. */
export const SELECTING = 'selecting';

interface Props {
    /** What `data-selectable` says round the message. */
    name: string;
    /** All of the message. */
    text: string;
    /** Whether that's Markdown, as a nano writes it. */
    isMarkdown: boolean;
    onReply: (part: string) => void;
}

/** Floats beside what someone selected in a message, to answer only that. */
export default function SelectionReply({ name, text, isMarkdown, onReply }: Props) {
    const selected = usePart(name, text, isMarkdown);

    if (!selected) {
        return null;
    }

    const { top, left, isBelow } = selected.place;

    return (
        <div
            className="absolute z-20 py-1 duration-75 animate-in fade-in-0 data-above:-translate-y-full"
            data-above={!isBelow || undefined}
            style={{ top, left }}
        >
            <Button
                variant="ghost"
                size="sm"
                className="bg-popover text-popover-foreground shadow-md ring-1 ring-foreground/10"
                // Or the press would end the selection before the click...
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => {
                    getSelection()?.removeAllRanges();
                    onReply(selected.text);
                }}
            >
                <ReplyIcon /> Reply
            </Button>
        </div>
    );
}

interface ReplyToSelectedProps {
    text: string;
    isMarkdown: boolean;
    onReply: (part?: string) => void;
}

/** The same under a text opened for selecting, where a phone puts its own menu beside the words. */
export function ReplyToSelected({ text, isMarkdown, onReply }: ReplyToSelectedProps) {
    const part = usePart(SELECTING, text, isMarkdown)?.text;
    const pressed = useRef<string>(undefined);

    return (
        <Button
            variant="secondary"
            // In sight however long the text is...
            className="sticky bottom-0"
            // Some phones end the selection with the press...
            onPointerDown={() => {
                pressed.current = part;
            }}
            onClick={() => {
                getSelection()?.removeAllRanges();
                onReply(part ?? pressed.current);
            }}
        >
            <ReplyIcon /> {part ? 'Reply to the selected text' : 'Reply to the whole message'}
        </Button>
    );
}

/** What's selected there, if the server would find it in the message. */
function usePart(name: string, text: string, isMarkdown: boolean) {
    const selected = useSelected(name);

    return selected && selected.text.length <= MAX_PART && holds(text, selected.text, isMarkdown)
        ? selected
        : undefined;
}
