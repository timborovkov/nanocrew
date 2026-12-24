import { PencilIcon } from 'lucide-react';
import { useState } from 'react';

import Markdown from '@/components/chat/Markdown';
import { Button } from '@/components/ui/button';
import { reveal } from '@/lib/reveal';

interface Props {
    /** What it says now. */
    saved: string;
    /** What someone typed instead. */
    draft: string | undefined;
    isGone: boolean;
    onType: (text: string) => void;
}

/** Drawn like a nano's answer, with links that work, until someone wants to change it. */
export default function Description({ saved, draft, isGone, onType }: Props) {
    const [isEditing, setEditing] = useState(false);

    if (saved === '' || draft !== undefined || isEditing) {
        return (
            <textarea
                ref={(element) => {
                    if (isEditing) {
                        element?.focus();
                    }
                }}
                aria-label="Description"
                placeholder="Add a description"
                dir="auto"
                rows={1}
                maxLength={10_000}
                className="-mx-1 block field-sizing-content min-h-7 w-[calc(100%+0.5rem)] resize-none rounded-md bg-transparent px-1 py-0.5 text-base outline-none placeholder:text-muted-foreground focus-visible:bg-muted md:text-body-lg"
                value={draft ?? saved}
                onChange={(event) => onType(event.target.value)}
                onBlur={() => setEditing(false)}
            />
        );
    }

    return (
        <div className="group/description relative pr-9">
            <Markdown text={reveal(saved)} />
            {!isGone && (
                <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label="Edit description"
                    title="Edit description"
                    className="absolute -top-0.5 right-0 text-muted-foreground opacity-0 group-hover/description:opacity-100 focus-visible:opacity-100 pointer-coarse:-top-2 pointer-coarse:opacity-60"
                    onClick={() => setEditing(true)}
                >
                    <PencilIcon />
                </Button>
            )}
        </div>
    );
}
