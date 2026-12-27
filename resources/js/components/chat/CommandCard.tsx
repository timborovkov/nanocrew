import { router } from '@inertiajs/react';
import { SquareTerminalIcon } from 'lucide-react';
import { useState } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { AGENTS } from '@/lib/coding';
import { reveal } from '@/lib/reveal';
import { orSay } from '@/lib/saves';
import type { AwaitedCommand } from '@/lib/types';

interface CommandCardProps {
    command: AwaitedCommand;
    /** Where its chat is. */
    chat: string;
}

/** A command or work of a coding agent that the nano goes on after, right above where its owner writes. */
export default function CommandCard({ command, chat }: CommandCardProps) {
    const [problem, setProblem] = useState<string>();
    const agent = command.agent && AGENTS[command.agent].name;
    const where = command.workplace
        ? `${agent} works on it in ${reveal(command.workplace)}. It goes on once that’s over.`
        : command.computer
          ? `Runs on ${reveal(command.computer)}.`
          : 'Runs on its computer. It goes on once that’s over.';

    function stop() {
        setProblem(undefined);
        router.post(
            `${chat}/stop`,
            {},
            // Async, or it would cancel a message that's on its way...
            { async: true, preserveScroll: true, preserveState: true, ...orSay(setProblem) },
        );
    }

    return (
        <section
            aria-label={
                command.computer ? 'A running command' : `Waits for ${agent ?? 'a command'}`
            }
            className="chat-column pb-2"
        >
            <div className="flex items-center gap-2 rounded-xl border bg-card py-1.5 pr-1.5 pl-3 text-body-sm">
                <SquareTerminalIcon aria-hidden="true" className="size-4 shrink-0" />
                <div className="min-w-0 flex-1 py-1">
                    <p dir="auto" className="truncate font-medium">
                        {command.what}
                    </p>
                    <p role="status" className="wrap-anywhere text-muted-foreground">
                        {where}
                    </p>
                </div>
                <Button variant="secondary" size="sm" onClick={stop}>
                    Stop
                </Button>
            </div>
            <Problem text={problem} className="mt-2" />
        </section>
    );
}
