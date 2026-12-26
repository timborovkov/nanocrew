import { Link } from '@inertiajs/react';

import ApprovalCard from '@/components/chat/ApprovalCard';
import TakeoverCard from '@/components/chat/TakeoverCard';
import ToolBlock from '@/components/chat/ToolBlock';
import Face from '@/components/Face';
import { linesOf } from '@/lib/activity';
import { approvalId, chatOf, placeOf } from '@/lib/approval-queue';
import type { Approval } from '@/lib/approval-queue';
import { wantsTakeover } from '@/lib/screen';
import { approvalNote } from '@/lib/teamwork';
import { shortTime } from '@/lib/time';
import type { Service } from '@/lib/types';

interface Props {
    approval: Approval;
    services: Service[];
}

/** What one nano asks, just as its chat shows it, and where that is. */
export default function ApprovalItem({ approval, services }: Props) {
    const { nano, card, held, said, group, since } = approval;
    const id = approvalId(card.message_id);
    const place = placeOf(approval);
    const note = approvalNote(nano.name, card.errand, group?.name);

    return (
        <li
            id={id}
            tabIndex={-1}
            aria-labelledby={`${id}-title`}
            className="rounded-2xl outline-offset-8 outline-none focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-solid data-found:outline-2 data-found:outline-ring data-found:outline-solid"
        >
            <div className="mb-3 flex items-center gap-3">
                <Face nano={nano} className="size-8" />
                <div className="min-w-0 flex-1">
                    <h2 id={`${id}-title`} className="text-body font-medium">
                        <Link
                            href={chatOf(approval)}
                            aria-label={`${nano.name}, open the chat`}
                            className="rounded-sm outline-none wrap-anywhere hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                        >
                            {nano.name}
                        </Link>
                    </h2>
                    {place && (
                        <p className="text-body-sm wrap-anywhere text-muted-foreground">{place}</p>
                    )}
                </div>
                <time dateTime={since} className="shrink-0 text-label text-muted-foreground">
                    {shortTime(since)}
                </time>
            </div>
            {said && (
                <p className="mb-3 line-clamp-4 max-w-(--chat-measure) text-body wrap-anywhere">
                    {said}
                </p>
            )}
            <div className="chat-log">
                {asksOf(approval).map(({ key, use, asked }) => (
                    <ToolBlock
                        key={key}
                        nanoId={nano.id}
                        use={use}
                        services={services}
                        asked={asked}
                        held
                        working={false}
                        startingComputer={false}
                        onOpen={() => undefined}
                    />
                ))}
                {wantsTakeover(card.questions) ? (
                    <TakeoverCard nano={nano} card={card} note={note} />
                ) : (
                    <ApprovalCard
                        nano={nano}
                        card={card}
                        held={held}
                        services={services}
                        note={note}
                    />
                )}
            </div>
        </li>
    );
}

/** The calls it asks about, with all that goes into them. */
function asksOf({ card }: Approval) {
    const lines = linesOf([], {
        cards: [card],
        runs: {},
        folds: false,
        opened: new Set(),
        kept: new Set(),
    });

    return lines.filter((line) => line.kind === 'used');
}
