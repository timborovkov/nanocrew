import { MessageSquareTextIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';

interface Props {
    count: number;
    /** What these are, such as open. */
    kind: string;
    isOpen: boolean;
    onOpen: (isOpen: boolean) => void;
}

/** Shows what people say about something, or lets someone start. */
export default function CommentsButton({ count, kind, isOpen, onOpen }: Props) {
    return (
        <Button
            variant="ghost"
            size={count > 0 ? 'sm' : 'icon'}
            aria-label={count > 0 ? `Comments, ${count} ${kind}` : 'Comments'}
            aria-expanded={isOpen}
            className="shrink-0 text-muted-foreground tabular-nums aria-expanded:bg-muted aria-expanded:text-foreground"
            onClick={() => onOpen(!isOpen)}
        >
            <MessageSquareTextIcon /> {count > 0 && count}
        </Button>
    );
}
