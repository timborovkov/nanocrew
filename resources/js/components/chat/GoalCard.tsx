import { InfinityIcon } from 'lucide-react';
import { useState } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { endGoal, goalFacts, goalStatus, pauseGoal, resumeGoal } from '@/lib/goals';
import type { Goal } from '@/lib/types';

/** What the nano keeps at until it's done, right above where its owner writes. */
export default function GoalCard({ goal }: { goal: Goal }) {
    const [problem, setProblem] = useState<string>();
    const [isEnding, setEnding] = useState(false);
    const isActive = goal.status === 'active';

    function act(action: (id: number, say: (problem: string) => void) => void) {
        setProblem(undefined);
        setEnding(false);
        action(goal.id, setProblem);
    }

    return (
        <section aria-label="Keeps at it" className="chat-column pb-2">
            <div className="flex items-start gap-2 rounded-xl border bg-card py-1.5 pr-1.5 pl-3 text-body-sm">
                <InfinityIcon aria-hidden="true" className="mt-1.5 size-4 shrink-0" />
                <div className="min-w-0 flex-1 py-1">
                    <details className="group/goal">
                        <summary
                            dir="auto"
                            className="cursor-pointer list-none truncate rounded-md font-medium outline-none group-open/goal:max-h-40 group-open/goal:overflow-y-auto group-open/goal:whitespace-pre-wrap focus-visible:ring-2 focus-visible:ring-ring"
                        >
                            {goal.text}
                        </summary>
                    </details>
                    <p role="status" className="wrap-anywhere text-muted-foreground">
                        {isEnding ? 'End it? What it made stays.' : goalStatus(goal)}
                    </p>
                    <p className="text-muted-foreground">{goalFacts(goal)}</p>
                </div>
                <div className="flex shrink-0 gap-1">
                    {isEnding ? (
                        <>
                            <Button variant="ghost" size="sm" onClick={() => setEnding(false)}>
                                Keep
                            </Button>
                            <Button variant="secondary" size="sm" onClick={() => act(endGoal)}>
                                End it
                            </Button>
                        </>
                    ) : (
                        <>
                            <Button variant="ghost" size="sm" onClick={() => setEnding(true)}>
                                End
                            </Button>
                            <Button
                                variant="secondary"
                                size="sm"
                                onClick={() => act(isActive ? pauseGoal : resumeGoal)}
                            >
                                {isActive ? 'Pause' : 'Resume'}
                            </Button>
                        </>
                    )}
                </div>
            </div>
            <Problem text={problem} className="mt-2" />
        </section>
    );
}
