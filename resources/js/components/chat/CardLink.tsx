import { ArrowUpIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { RefObject } from 'react';

import { Button } from '@/components/ui/button';
import { cardId, jumpTo } from '@/lib/jump';
import { wantsLogin, wantsTakeover } from '@/lib/screen';
import type { Card } from '@/lib/types';

interface Props {
    /** The oldest one that waits. */
    card: Card;
    /** How many wait in all. */
    count: number;
    scroller: RefObject<HTMLDivElement | null>;
}

/** A way back to something that waits for its owner, while the chat has moved on past it. */
export default function CardLink({ card, count, scroller }: Props) {
    const id = cardId(card.message_id);
    const label =
        count > 1
            ? `${count} things wait for you`
            : wantsTakeover(card.questions)
              ? 'It needs you in its browser'
              : wantsLogin(card.questions)
                ? 'It needs a login from you'
                : 'Something waits for your OK';
    const [isAway, setIsAway] = useState(false);

    useEffect(() => {
        const element = document.getElementById(id);

        if (!element) {
            return undefined;
        }

        const view = new IntersectionObserver(
            (entries) => setIsAway(!entries.at(-1)?.isIntersecting),
            { root: scroller.current },
        );

        view.observe(element);

        return () => view.disconnect();
    }, [id, scroller]);

    return isAway ? (
        <Button
            variant="outline"
            size="sm"
            className="pointer-events-auto rounded-full text-warning hover:text-warning dark:bg-popover dark:hover:bg-muted"
            onClick={() => jumpTo(id)}
        >
            <ArrowUpIcon />
            {label}
        </Button>
    ) : null;
}
