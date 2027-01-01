import { ExternalLinkIcon, MessageSquarePlusIcon } from 'lucide-react';
import type { KeyboardEvent, Ref } from 'react';

import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import type { Value } from '@/lib/formulas';
import { reveal } from '@/lib/reveal';
import { linkIn } from '@/lib/sheets';

interface Props {
    ref: Ref<HTMLTextAreaElement>;
    /** Which cell it is, such as B2. */
    name: string;
    written: string;
    value: Value;
    canEdit: boolean;
    /** Start a comment about this cell. */
    onComment?: () => void;
    onWrite: (typed: string) => void;
    /** They're done, and go on with the cell below or stay. It says whether there was one to go to. */
    onDone: (goesOn: boolean) => boolean;
}

/** All that's in one cell, to read and to change. */
export default function SheetField(props: Props) {
    const { ref, name, written, value, canEdit, onComment, onWrite, onDone } = props;
    const link = linkIn(value);

    function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
        if (event.nativeEvent.isComposing) {
            return;
        }

        if (event.key === 'Enter' && !event.shiftKey) {
            event.preventDefault();

            // Leaving the field is what keeps the change...
            if (!onDone(true)) {
                event.currentTarget.blur();
            }
        } else if (event.key === 'Escape') {
            // Not the whole panel...
            event.preventDefault();
            event.currentTarget.value = written;
            onDone(false);
        }
    }

    return (
        <div className="flex shrink-0 items-start gap-2 border-b px-3 py-1.5 print:hidden">
            <span className="min-w-10 py-1 text-body-sm text-muted-foreground tabular-nums">
                {name}
            </span>
            <textarea
                ref={ref}
                aria-label={`What’s in ${name}`}
                dir="auto"
                rows={1}
                readOnly={!canEdit}
                enterKeyHint="done"
                defaultValue={canEdit ? written : reveal(written)}
                className="field-sizing-content max-h-32 min-w-0 flex-1 resize-none rounded-md bg-transparent px-1.5 py-1 text-base outline-none focus:bg-muted md:text-body"
                onBlur={(event) => canEdit && onWrite(event.currentTarget.value)}
                onKeyDown={onKeyDown}
            />
            {link && (
                <a
                    href={link}
                    target="_blank"
                    rel="noreferrer noopener nofollow"
                    title={link}
                    aria-label="Open the link in this cell"
                    className={buttonVariants({ variant: 'ghost', size: 'icon-sm' })}
                >
                    <ExternalLinkIcon />
                </a>
            )}
            {onComment && (
                <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={`Comment on ${name}`}
                    title={`Comment on ${name}`}
                    className="text-muted-foreground"
                    onClick={onComment}
                >
                    <MessageSquarePlusIcon />
                </Button>
            )}
        </div>
    );
}
