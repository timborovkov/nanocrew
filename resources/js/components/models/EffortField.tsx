import Choice from '@/components/Choice';
import Field from '@/components/Field';
import { EFFORTS } from '@/lib/models';
import type { Effort } from '@/lib/types';

const NONE = 'none';

interface Props {
    effort: Effort | null;
    /** What the first option is called, which means having chosen nothing here. */
    fallback: string;
    hint?: string;
    onChange: (effort: Effort | null) => void;
}

/** How much nanos think before they answer. */
export default function EffortField({ effort, fallback, hint, onChange }: Props) {
    return (
        <Field label="Thinking effort" hint={hint}>
            {(control) => (
                <Choice<Effort | typeof NONE>
                    {...control}
                    value={effort ?? NONE}
                    options={[{ value: NONE, label: fallback }, ...EFFORTS]}
                    onChange={(next) => onChange(next === NONE ? null : next)}
                />
            )}
        </Field>
    );
}
