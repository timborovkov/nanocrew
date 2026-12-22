import { usePage } from '@inertiajs/react';
import { useState } from 'react';

import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogTitle,
    DialogTrigger,
} from '@/components/ui/dialog';
import { Spinner } from '@/components/ui/spinner';
import { useLiveProp } from '@/lib/feed';
import { reveal } from '@/lib/reveal';
import type { ServerTool, ToolText } from '@/lib/types';

/** Opens everything a nano is told about a tool. */
export default function WholeTool({ tool }: { tool: ServerTool }) {
    return (
        <Dialog>
            <DialogTrigger render={<Button variant="outline" size="sm" />}>
                Everything the nano sees
            </DialogTrigger>
            <DialogContent size="md">
                <div className="space-y-1 p-6 pr-12 pb-4">
                    <DialogTitle className="break-all">{reveal(tool.name)}</DialogTitle>
                    <DialogDescription>
                        To the letter, with characters that can’t be seen spelled out.
                    </DialogDescription>
                </div>
                <Text id={tool.id} />
            </DialogContent>
        </Dialog>
    );
}

function Text({ id }: { id: number }) {
    const { toolText } = usePage<{ toolText?: ToolText | null }>().props;
    const [query] = useState({ tool: String(id) });
    const [text, setText] = useState<ToolText>();

    useLiveProp('toolText', query);

    // Other visits don't load this prop, so hold on to the last one. It may still be another tool's...
    if (toolText && toolText.id === id && toolText !== text) {
        setText(toolText);
    }

    if (!text) {
        return (
            <div className="p-6 pt-0">
                <Spinner />
            </div>
        );
    }

    return (
        <pre
            // Long, and nothing in it takes focus, so arrow keys need something to scroll...
            tabIndex={0}
            aria-label="What the nano sees"
            className="min-h-0 overflow-y-auto border-t p-6 font-mono text-body-sm break-words whitespace-pre-wrap outline-none focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:ring-inset"
        >
            {reveal(
                `${text.name}\n\n${text.description}\n\n${JSON.stringify(text.inputs, null, 2)}`,
            )}
        </pre>
    );
}
