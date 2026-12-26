import { CopyIcon, ReplyIcon, TextSelectIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import type { ReactNode } from 'react';

import { PlayItem } from '@/components/chat/Listen';
import Markdown from '@/components/chat/Markdown';
import { ReplyToSelected, SELECTING } from '@/components/chat/SelectionReply';
import { Button } from '@/components/ui/button';
import { ContextMenu, ContextMenuContent, ContextMenuTrigger } from '@/components/ui/context-menu';
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog';
import { DropdownMenuItem } from '@/components/ui/dropdown-menu';
import { currentReading } from '@/lib/aloud';
import type { Reading } from '@/lib/aloud';
import { copyText } from '@/lib/clipboard';
import { useTouch } from '@/lib/touch';

interface Props {
    /** What copying gives. */
    text: string;
    /** Whether that's Markdown, as a nano writes it. */
    isMarkdown: boolean;
    onReply?: (part?: string) => void;
    reading?: Reading;
    /** The message itself. */
    children: ReactNode;
}

/** Lets a finger that rests on a message open what can be done with it. A mouse has `MessageActions`. */
export default function MessageMenu(props: Props) {
    const isTouch = useTouch();

    return isTouch && (props.text || props.onReply) ? <HeldMessage {...props} /> : props.children;
}

function HeldMessage({ text, isMarkdown, onReply, reading, children }: Props) {
    const message = useRef<HTMLDivElement>(null);
    const movesOn = useRef(false);
    const [isOpen, setIsOpen] = useState(false);
    const [isSelecting, setIsSelecting] = useState(false);
    const [result, setResult] = useState('');

    async function copy() {
        setResult((await copyText(text)) ? 'Copied' : 'Couldn’t copy');
        setTimeout(() => setResult(''), 1500);
    }

    /** The same menu, for whoever can't rest a finger on it, such as with a screen reader. */
    function openHere() {
        const { left = 0, bottom = 0 } = message.current?.getBoundingClientRect() ?? {};

        message.current?.dispatchEvent(
            new MouseEvent('contextmenu', {
                bubbles: true,
                cancelable: true,
                clientX: left,
                clientY: bottom,
            }),
        );
    }

    return (
        <>
            <ContextMenu open={isOpen} onOpenChange={setIsOpen}>
                <ContextMenuTrigger
                    ref={message}
                    className="chat-held"
                    // Letting go of a link or a picture mustn't open that too...
                    onClickCapture={(event) => {
                        if (isOpen) {
                            event.preventDefault();
                            event.stopPropagation();
                        }
                    }}
                >
                    {children}
                </ContextMenuTrigger>
                <ContextMenuContent
                    // Replying moves on to the text box, and reading aloud may ask something first, so
                    // the message shouldn't take the focus back...
                    finalFocus={() => {
                        const stays = !movesOn.current && currentReading()?.step !== 'notice';
                        movesOn.current = false;

                        return stays;
                    }}
                >
                    {onReply && (
                        <DropdownMenuItem
                            onClick={() => {
                                movesOn.current = true;
                                onReply();
                            }}
                        >
                            <ReplyIcon /> Reply
                        </DropdownMenuItem>
                    )}
                    {text && (
                        <>
                            <DropdownMenuItem onClick={() => void copy()}>
                                <CopyIcon /> Copy
                            </DropdownMenuItem>
                            <DropdownMenuItem
                                onClick={() => {
                                    movesOn.current = true;
                                    setIsSelecting(true);
                                }}
                            >
                                <TextSelectIcon /> Select text
                            </DropdownMenuItem>
                        </>
                    )}
                    {reading && <PlayItem reading={reading} />}
                </ContextMenuContent>
            </ContextMenu>
            <Button
                variant="secondary"
                size="sm"
                className="sr-only focus-visible:not-sr-only"
                onClick={openHere}
            >
                Message options
            </Button>
            <span
                role="status"
                className="pointer-events-none absolute right-0 -bottom-3 z-10 rounded-full bg-primary px-2.5 py-0.5 text-label text-primary-foreground empty:hidden"
            >
                {result}
            </span>
            <Dialog open={isSelecting} onOpenChange={setIsSelecting}>
                <DialogContent
                    size="md"
                    // Replying moves on to the text box...
                    finalFocus={() => {
                        const stays = !movesOn.current;
                        movesOn.current = false;

                        return stays;
                    }}
                >
                    <DialogTitle>Select text</DialogTitle>
                    <div
                        data-selectable={onReply && SELECTING}
                        className="text-body-lg wrap-anywhere select-text"
                    >
                        {isMarkdown ? (
                            <Markdown text={text} />
                        ) : (
                            <p dir="auto" className="whitespace-pre-wrap">
                                {text}
                            </p>
                        )}
                    </div>
                    {onReply && (
                        <ReplyToSelected
                            text={text}
                            isMarkdown={isMarkdown}
                            onReply={(part) => {
                                movesOn.current = true;
                                setIsSelecting(false);
                                onReply(part);
                            }}
                        />
                    )}
                </DialogContent>
            </Dialog>
        </>
    );
}
