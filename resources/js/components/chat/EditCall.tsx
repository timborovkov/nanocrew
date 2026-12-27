import { useEffect, useRef } from 'react';

import Field from '@/components/Field';
import Problem from '@/components/Problem';
import { Textarea } from '@/components/ui/textarea';
import type { EditedText } from '@/lib/edits';
import type { Edits } from '@/lib/use-edits';

interface Props {
    edits: Edits;
    texts: EditedText[];
}

/** What a nano wants to send, for its owner to change on the card. */
export default function EditCall({ edits, texts }: Props) {
    const form = useRef<HTMLFormElement>(null);

    useEffect(() => {
        form.current?.querySelector('textarea')?.focus();
    }, []);

    return (
        <form
            ref={form}
            id={edits.formId}
            onSubmit={edits.send}
            className="mt-3 space-y-4 text-body text-foreground"
        >
            {texts.map((one) => (
                <Field
                    key={`${one.call}-${one.field}`}
                    label={one.label}
                    hint={
                        one.hadHidden
                            ? 'Some characters that nobody can see were left out here.'
                            : undefined
                    }
                >
                    {(control) => (
                        <Textarea
                            {...control}
                            required
                            value={one.text}
                            className="max-h-96"
                            onChange={(event) => edits.change(one, event.target.value)}
                        />
                    )}
                </Field>
            ))}
            <Problem text={edits.problem} />
        </form>
    );
}
