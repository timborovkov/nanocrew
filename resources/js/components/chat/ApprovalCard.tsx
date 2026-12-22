import { Link, router } from '@inertiajs/react';
import { useState } from 'react';

import { Button } from '@/components/ui/button';
import { serviceCall } from '@/lib/tools';
import type { Nano, Review, Service } from '@/lib/types';

interface Props {
    nano: Nano;
    /** The message the calls are in, because a provider can use their IDs again later. */
    messageId: number | null;
    calls: string[];
    /** The tools they use. */
    tools: string[];
    /** The ones among them that can't run any more, even with a yes. */
    outdated: string[];
    services: Service[];
}

export default function ApprovalCard(props: Props) {
    const { nano, messageId, calls, tools, outdated, services } = props;
    const commands = tools.every((tool) => tool === 'run_command');
    const uses = tools.flatMap((tool) => serviceCall(tool, services) ?? []);
    const lost = outdated.flatMap((tool) => serviceCall(tool, services) ?? []);
    const nothingLeft = outdated.length === calls.length;
    const unseen = nothingLeft ? [] : uses.filter(({ review }) => review);
    const [first] = uses;
    const [sending, setSending] = useState(false);

    function answer(approve: boolean) {
        router.post(
            `/nanos/${nano.id}/approvals`,
            { message_id: messageId, calls, approve },
            {
                preserveScroll: true,
                preserveState: true,
                onStart: () => setSending(true),
                onFinish: () => setSending(false),
            },
        );
    }

    return (
        <section
            aria-label="Needs your OK"
            className="flex max-w-[39rem] flex-wrap items-center gap-3 rounded-2xl bg-muted px-4 py-3"
        >
            <p className="flex-1 text-body font-medium">
                {calls.length === 1 && first
                    ? `Use “${first.tool}” on ${first.name}?`
                    : question(calls.length, commands)}
            </p>
            {nothingLeft ? (
                <Button disabled={sending} onClick={() => answer(false)}>
                    Continue without {calls.length === 1 ? 'it' : 'them'}
                </Button>
            ) : (
                <>
                    <Button variant="secondary" disabled={sending} onClick={() => answer(false)}>
                        {commands ? 'Don’t run' : 'Don’t allow'}
                    </Button>
                    <Button disabled={sending} onClick={() => answer(true)}>
                        {commands ? 'Run' : 'Allow'}
                    </Button>
                </>
            )}
            {lost.length > 0 && (
                <p className="w-full text-body-sm text-muted-foreground">
                    {names(lost)} changed or went away since {nano.name} asked, so it won’t be used.{' '}
                    {nothingLeft && `${nano.name} can ask again.`}
                </p>
            )}
            {unseen.length > 0 && (
                <p className="w-full text-body-sm text-muted-foreground">
                    {unseenText(unseen)}
                    {[...new Map(unseen.map(({ id, name }) => [id, name]))].map(([id, name]) => (
                        <Link
                            key={id}
                            href={`/settings/connections/${id}`}
                            className="ml-1 underline underline-offset-4 hover:text-foreground"
                        >
                            Look at {name}
                        </Link>
                    ))}
                </p>
            )}
        </section>
    );
}

function unseenText(unseen: { tool: string; review?: Review }[]): string {
    const [only] = unseen;

    if (new Set(unseen.map(({ tool }) => tool)).size > 1 || !only) {
        return `${names(unseen)} are new or changed since you last looked.`;
    }

    return only.review === 'new'
        ? `${names(unseen)} is new since you connected this.`
        : `${names(unseen)} changed since you last looked at it.`;
}

function names(uses: { tool: string }[]): string {
    return [...new Set(uses.map(({ tool }) => `“${tool}”`))].join(', ');
}

function question(count: number, commands: boolean): string {
    if (commands) {
        return count === 1 ? 'Run this command?' : `Run these ${count} commands?`;
    }

    return count === 1 ? 'Allow this?' : `Allow these ${count} actions?`;
}
