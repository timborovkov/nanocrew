import { CheckIcon, CopyIcon, EllipsisIcon, ReplyIcon } from 'lucide-react';
import { useRef, useState } from 'react';

import { PlayButtons } from '@/components/chat/Listen';
import CopyButton from '@/components/chat/CopyButton';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { copyText } from '@/lib/clipboard';

interface Props {
    /** What copying gives. Nothing to copy if it's empty. */
    text: string;
    onReply?: () => void;
    /** Where it can be read aloud from, and its key there. */
    place?: string;
    name: string;
}

/** What someone can do with a message. A finger needs more room, so there it's one button. */
export default function MessageActions({ text, onReply, place, name }: Props) {
    if (!text && !onReply) {
        return null;
    }

    return (
        <div className="chat-actions flex">
            {place && (
                <span className="chat-actions-hidden flex">
                    <PlayButtons reading={{ place, key: name }} label="Read aloud" />
                </span>
            )}
            <span className="chat-actions-hidden flex pointer-coarse:hidden">
                {onReply && (
                    <Button
                        variant="ghost"
                        size="icon-sm"
                        aria-label="Reply"
                        className="text-muted-foreground"
                        onClick={onReply}
                    >
                        <ReplyIcon />
                    </Button>
                )}
                {text && <CopyButton label="Copy message" read={() => text} />}
            </span>
            <span className="hidden pointer-coarse:flex">
                {onReply ? (
                    <TouchMenu text={text} onReply={onReply} />
                ) : (
                    <CopyButton label="Copy message" read={() => text} />
                )}
            </span>
        </div>
    );
}

function TouchMenu({ text, onReply }: { text: string; onReply: () => void }) {
    const replied = useRef(false);
    const [result, setResult] = useState('');

    async function copy() {
        setResult((await copyText(text)) ? 'Copied' : 'Couldn’t copy');
        setTimeout(() => setResult(''), 1500);
    }

    return (
        <DropdownMenu>
            <span role="status" className="sr-only">
                {result}
            </span>
            <DropdownMenuTrigger
                render={
                    <Button
                        variant="ghost"
                        size="icon-sm"
                        aria-label="Message options"
                        className="text-muted-foreground"
                    />
                }
            >
                {result === 'Copied' ? <CheckIcon /> : <EllipsisIcon />}
            </DropdownMenuTrigger>
            <DropdownMenuContent
                align="end"
                // Replying moves on to the text box, so the button shouldn't take the focus back...
                finalFocus={() => {
                    const stays = !replied.current;
                    replied.current = false;

                    return stays;
                }}
            >
                <DropdownMenuItem
                    onClick={() => {
                        replied.current = true;
                        onReply();
                    }}
                >
                    <ReplyIcon /> Reply
                </DropdownMenuItem>
                {text && (
                    <DropdownMenuItem onClick={() => void copy()}>
                        <CopyIcon /> Copy
                    </DropdownMenuItem>
                )}
            </DropdownMenuContent>
        </DropdownMenu>
    );
}
