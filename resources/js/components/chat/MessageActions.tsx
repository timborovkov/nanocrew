import { ReplyIcon } from 'lucide-react';

import { PlayButtons } from '@/components/chat/Listen';
import CopyButton from '@/components/chat/CopyButton';
import { Button } from '@/components/ui/button';
import type { Reading } from '@/lib/aloud';

interface Props {
    /** What copying gives. Nothing to copy if it's empty. */
    text: string;
    onReply?: () => void;
    reading?: Reading;
}

/** What someone can do with a message with a mouse. A finger has `MessageMenu`, and only stops a reading here. */
export default function MessageActions({ text, onReply, reading }: Props) {
    if (!text && !onReply) {
        return null;
    }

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
                        onClick={() => onReply()}
                    >
                        <ReplyIcon />
                    </Button>
                )}
                {text && <CopyButton label="Copy message" read={() => text} />}
            </span>
        </div>
    );
}
