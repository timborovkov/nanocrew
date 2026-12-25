import { CheckIcon, CopyIcon, EllipsisIcon, ReplyIcon } from 'lucide-react';
import { useRef, useState } from 'react';

import { PlayButtons, PlayItem } from '@/components/chat/Listen';
import CopyButton from '@/components/chat/CopyButton';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { currentReading } from '@/lib/aloud';
import type { Reading } from '@/lib/aloud';
import { copyText } from '@/lib/clipboard';

interface Props {
    /** What copying gives. Nothing to copy if it's empty. */
    text: string;
    onReply?: () => void;
    /** Where it can be read aloud from, and its key there. */
    place?: string;
    name: string;
}

/** What someone can do with a message. A finger needs more room, so there it's one button until it's read aloud. */
export default function MessageActions({ text, onReply, place, name }: Props) {
    if (!text && !onReply) {
        return null;
    }

    const reading = place ? { place, key: name } : undefined;

    return (
        <div className="chat-actions flex">
            {reading && (
                <span className="chat-actions-hidden flex pointer-coarse:not-has-data-reading:hidden">
                    <PlayButtons reading={reading} label="Read aloud" />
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
                {onReply || reading ? (
                    <TouchMenu text={text} onReply={onReply} reading={reading} />
                ) : (
                    <CopyButton label="Copy message" read={() => text} />
                )}
            </span>
        </div>
    );
}

interface MenuProps {
    text: string;
    onReply?: () => void;
    reading?: Reading;
}

function TouchMenu({ text, onReply, reading }: MenuProps) {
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
                // Replying moves on to the text box, and reading aloud may ask something first, so the
                // button shouldn't take the focus back...
                finalFocus={() => {
                    const stays = !replied.current && currentReading()?.step !== 'notice';
                    replied.current = false;

                    return stays;
                }}
            >
                {onReply && (
                    <DropdownMenuItem
                        onClick={() => {
                            replied.current = true;
                            onReply();
                        }}
                    >
                        <ReplyIcon /> Reply
                    </DropdownMenuItem>
                )}
                {text && (
                    <DropdownMenuItem onClick={() => void copy()}>
                        <CopyIcon /> Copy
                    </DropdownMenuItem>
                )}
                {reading && <PlayItem reading={reading} />}
            </DropdownMenuContent>
        </DropdownMenu>
    );
}
