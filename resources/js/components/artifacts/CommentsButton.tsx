import { MessageSquareTextIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';
import type { CommentsState } from '@/lib/use-comments';

/** Shows what people say about an artifact, or lets someone start. */
export default function CommentsButton({ state }: { state: CommentsState }) {
    const { threads, isOpen, onOpen } = state;
    const count = threads.filter(({ comment }) => !comment.is_done).length;

    return (
        <Button
            variant="ghost"
            size={count > 0 ? 'sm' : 'icon'}
            aria-label={count > 0 ? `Comments, ${count} open` : 'Comments'}
            aria-expanded={isOpen}
            className="shrink-0 text-muted-foreground tabular-nums aria-expanded:bg-muted aria-expanded:text-foreground"
            onClick={() => onOpen(!isOpen)}
        >
            <MessageSquareTextIcon /> {count > 0 && count}
        </Button>
    );
}
