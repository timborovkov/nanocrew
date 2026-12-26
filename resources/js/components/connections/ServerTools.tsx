import { router } from '@inertiajs/react';
import { useState } from 'react';

import Choice from '@/components/Choice';
import WholeTool from '@/components/connections/WholeTool';
import Problem from '@/components/Problem';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { reveal } from '@/lib/reveal';
import { NOT_SAVED, orSay } from '@/lib/saves';
import { toolLabel } from '@/lib/tools';
import type { ServerTool, ToolRule } from '@/lib/types';

const RULES: Record<ToolRule, string> = {
    default: 'Default',
    allow: 'Allow',
    ask: 'Ask',
    block: 'Block',
};

const RULE_OPTIONS = (Object.keys(RULES) as ToolRule[]).map((value) => ({
    value,
    label: RULES[value],
}));

interface Props {
    serverId: number;
    tools: ServerTool[];
}

/** What a server can do, and when its owner wants to be asked. */
export default function ServerTools({ serverId, tools }: Props) {
    const [saving, setSaving] = useState(false);
    const [error, setError] = useState<string>();
    const leftOut = tools.filter(({ left_out }) => left_out).length;
    const unseen = tools.filter(({ review }) => review !== 'seen');

    // What was on screen goes along, so a choice can't count for something that just changed...
    function choose(chosen: ServerTool[], rule: ToolRule | null) {
        router.put(
            `/settings/connections/${serverId}/tools`,
            { tools: chosen.map(({ id, fingerprint }) => ({ id, fingerprint })), rule },
            {
                preserveScroll: true,
                preserveState: true,
                ...orSay(setError),
                onStart: () => setSaving(true),
                onSuccess: () => setError(undefined),
                onError: (errors) => {
                    setError(errors.rule ?? NOT_SAVED);
                    router.reload();
                },
                onFinish: () => setSaving(false),
            },
        );
    }

    return (
        <section aria-labelledby="tools" className="space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 id="tools" className="text-heading3 font-medium">
                    Tools
                </h2>
                {tools.length > 1 && (
                    <DropdownMenu>
                        <DropdownMenuTrigger
                            render={<Button variant="outline" size="sm" disabled={saving} />}
                        >
                            Set all
                        </DropdownMenuTrigger>
                        <DropdownMenuContent align="end">
                            {RULE_OPTIONS.map(({ value, label }) => (
                                <DropdownMenuItem key={value} onClick={() => choose(tools, value)}>
                                    {label}
                                </DropdownMenuItem>
                            ))}
                        </DropdownMenuContent>
                    </DropdownMenu>
                )}
            </div>
            <p className="text-body-sm text-muted-foreground">
                Default follows the nano’s approval setting, and asks you when a nano that can’t use
                this connection wants something from it through one that can. Allow covers that too,
                and counts until the tool changes. The names and descriptions come from the server.
            </p>
            {unseen.length > 0 && (
                <div className="flex flex-wrap items-center gap-3 rounded-xl bg-muted px-4 py-3">
                    <p className="min-w-60 flex-1 text-body">
                        {unseen.length === 1
                            ? '1 tool is new or changed. Read what it says about itself below. Until you do, your nanos ask before they use it. Nanos that have it also get what they save to memory and the routines they set up checked, unless they never ask.'
                            : `${unseen.length} tools are new or changed. Read what they say about themselves below. Until you do, your nanos ask before they use them. Nanos that have them also get what they save to memory and the routines they set up checked, unless they never ask.`}
                    </p>
                    <Button
                        variant="secondary"
                        disabled={saving}
                        onClick={() => choose(unseen, null)}
                    >
                        I looked at {unseen.length === 1 ? 'it' : 'them'}
                    </Button>
                </div>
            )}
            {leftOut > 0 && <LeftOut count={leftOut} />}
            <Problem text={error} />
            {tools.length === 0 && (
                <p className="text-body text-muted-foreground">It has no tools.</p>
            )}
            <ul className="divide-y rounded-xl border empty:hidden">
                {tools.map((tool) => (
                    <li key={tool.id} className="flex items-start gap-4 p-4">
                        <ToolSummary tool={tool} />
                        <Choice
                            size="sm"
                            aria-label={`Rule for ${toolLabel(tool.name)}`}
                            className="w-24 shrink-0"
                            value={tool.rule}
                            options={RULE_OPTIONS}
                            disabled={saving}
                            onChange={(rule) => choose([tool], rule)}
                        />
                    </li>
                ))}
            </ul>
        </section>
    );
}

function LeftOut({ count }: { count: number }) {
    return (
        <p className="rounded-xl bg-muted px-4 py-3 text-body">
            {count === 1 ? '1 tool is' : `${count} tools are`} left out for some of your nanos. A
            nano can use 500 tools, or fewer long ones, from all its connections together. Block the
            ones they don’t need to make room.
        </p>
    );
}

function ToolSummary({ tool }: { tool: ServerTool }) {
    const { name, description, review, read_only, problem, left_out, says_more } = tool;
    const unread = review !== 'seen';

    return (
        <div className="min-w-0 flex-1 space-y-1">
            <p className="flex flex-wrap items-center gap-2">
                <span className="text-body font-medium break-words">{toolLabel(name)}</span>
                {review !== 'seen' && (
                    <Badge variant="secondary">{review === 'new' ? 'New' : 'Changed'}</Badge>
                )}
                {read_only && <Badge variant="secondary">Says it only reads</Badge>}
                {left_out && <Badge variant="outline">Left out</Badge>}
            </p>
            {problem && (
                <p className="text-body-sm text-destructive">It can’t be used. {problem}</p>
            )}
            <p className="text-body-sm break-words whitespace-pre-line text-muted-foreground">
                {reveal(description) || 'No description.'}
            </p>
            {unread && <Everything tool={tool} />}
            {!unread && says_more && !problem && (
                <p className="text-body-sm">
                    It tells the nano more than you see here. Look under Details.
                </p>
            )}
            {!unread && (
                <details className="text-body-sm text-muted-foreground">
                    <summary className="w-fit cursor-pointer rounded-sm outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:py-2.5">
                        Details
                    </summary>
                    <div className="mt-2 space-y-2">
                        <NameAndInputs tool={tool} />
                        {!problem && <WholeTool tool={tool} />}
                    </div>
                </details>
            )}
        </div>
    );
}

/** All that nanos are told about a tool, with nothing folded away, for whoever has to judge it. */
function Everything({ tool }: { tool: ServerTool }) {
    return (
        <div className="space-y-2 pt-1 text-body-sm text-muted-foreground">
            <NameAndInputs tool={tool} />
            {tool.unread_inputs !== null && (
                <>
                    <p>Everything nanos are told about its inputs:</p>
                    <pre className="font-mono break-words whitespace-pre-wrap">
                        {reveal(JSON.stringify(tool.unread_inputs, null, 2))}
                    </pre>
                </>
            )}
        </div>
    );
}

function NameAndInputs({ tool: { name, inputs } }: { tool: ServerTool }) {
    return (
        <>
            <p>
                The server calls it{' '}
                <code className="font-mono break-all text-foreground">{reveal(name)}</code>.
            </p>
            {inputs.length > 0 && <Inputs inputs={inputs} />}
        </>
    );
}

function Inputs({ inputs }: Pick<ServerTool, 'inputs'>) {
    return (
        <ul aria-label="Inputs" className="space-y-1">
            {inputs.map((input) => (
                <li key={input.name} className="break-words">
                    <code className="font-mono text-foreground">{reveal(input.name)}</code>
                    {!input.required && ' (optional)'} {reveal(input.description)}
                </li>
            ))}
        </ul>
    );
}
