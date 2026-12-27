import { CheckIcon } from 'lucide-react';
import { useState } from 'react';

import ChatCard from '@/components/chat/ChatCard';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { howItStands, pick, withClick } from '@/lib/questions';
import type { Asked } from '@/lib/questions';
import { cn } from '@/lib/utils';

/** Something the nano asked, with answers to click. Whatever its owner writes instead is an answer too. */
export default function QuestionCard({ asked }: { asked: Asked }) {
    const [clicked, setClicked] = useState<number>();
    const [problem, setProblem] = useState<string>();
    const now = withClick(asked, clicked);
    const id = `question-${asked.id}`;

    function choose(option: number) {
        setClicked(option);
        setProblem(undefined);
        // The button they pressed goes away, and whoever uses the keyboard should stay here...
        document.getElementById(id)?.focus({ preventScroll: true });
        pick(asked.id, option, (reason) => {
            setClicked(undefined);
            setProblem(reason);
        });
    }

    return (
        <ChatCard
            id={id}
            label="Question"
            title={
                <span dir="auto" className="whitespace-pre-wrap">
                    {now.text}
                </span>
            }
            actions={
                <div className="grid w-full gap-2">
                    <ul aria-label="Answers" className="grid gap-1.5">
                        {now.options.map((option, index) => (
                            <li key={option.label}>
                                {now.status === 'open' ? (
                                    <Button
                                        variant="outline"
                                        className="h-auto w-full flex-col items-start gap-0.5 px-3 py-2 text-start whitespace-normal"
                                        onClick={() => choose(index)}
                                    >
                                        <OptionText {...option} />
                                    </Button>
                                ) : (
                                    <Closed {...option} isPicked={index === now.picked} />
                                )}
                            </li>
                        ))}
                    </ul>
                    <Problem text={problem} />
                </div>
            }
        >
            <p role="status">{howItStands(now)}</p>
        </ChatCard>
    );
}

function OptionText({ label, about }: Asked['options'][number]) {
    return (
        <>
            <span dir="auto" className="wrap-anywhere">
                {label}
            </span>
            {about && (
                <span
                    dir="auto"
                    className="text-body-sm font-normal wrap-anywhere text-muted-foreground"
                >
                    {about}
                </span>
            )}
        </>
    );
}

/** An option that can't be clicked any more. */
function Closed({ isPicked, ...option }: Asked['options'][number] & { isPicked: boolean }) {
    return (
        <p
            className={cn(
                'flex items-start gap-2 rounded-lg px-3 py-1 text-body',
                isPicked ? 'bg-secondary py-2 font-medium' : 'text-muted-foreground',
            )}
        >
            {isPicked && <CheckIcon aria-label="Picked" className="mt-0.5 size-4 shrink-0" />}
            <span className="grid min-w-0 gap-0.5">
                {isPicked ? <OptionText {...option} /> : option.label}
            </span>
        </p>
    );
}
