import { router } from '@inertiajs/react';
import { useState } from 'react';

import WholeTool from '@/components/connections/WholeTool';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from '@/components/ui/select';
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

const RULE_IDS = Object.keys(RULES) as ToolRule[];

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
                <h2 id="tools" className="text-body-lg font-medium">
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
                            {RULE_IDS.map((rule) => (
                                <DropdownMenuItem key={rule} onClick={() => choose(tools, rule)}>
                                    {RULES[rule]}
                                </DropdownMenuItem>
                            ))}
                        </DropdownMenuContent>
                    </DropdownMenu>
                )}
            </div>
            <p className="text-body-sm text-muted-foreground">
                Default follows the nano’s approval setting. Allow counts until the tool changes.
                The names and descriptions come from the server.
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
            {error && (
                <p role="alert" className="text-body-sm text-destructive">
                    {error}
                </p>
            )}
            {tools.length === 0 && (
                <p className="text-body text-muted-foreground">It has no tools.</p>
            )}
            <ul className="divide-y rounded-xl border empty:hidden">
                {tools.map((tool) => (
                    <li key={tool.id} className="flex items-start gap-4 p-4">
                        <ToolSummary tool={tool} />
                        <Select
                            value={tool.rule}
                            items={RULES}
                            disabled={saving}
                            onValueChange={(rule) => rule && choose([tool], rule)}
                        >
                            <SelectTrigger
                                size="sm"
                                aria-label={`Rule for ${toolLabel(tool.name)}`}
                                className="w-24 shrink-0"
                            >
                                <SelectValue />
                            </SelectTrigger>
                            <SelectContent>
                                {RULE_IDS.map((rule) => (
                                    <SelectItem key={rule} value={rule}>
                                        {RULES[rule]}
                                    </SelectItem>
                                ))}
                            </SelectContent>
                        </Select>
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
            nano has room for 100 tools, or fewer long ones, from all its connections together.
            Block the ones they don’t need to make room.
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
                {review !== 'seen' && <Badge>{review === 'new' ? 'New' : 'Changed'}</Badge>}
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
                    <summary className="w-fit cursor-pointer hover:text-foreground">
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
