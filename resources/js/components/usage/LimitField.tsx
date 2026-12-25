import { useState } from 'react';

import Field from '@/components/Field';
import { Input } from '@/components/ui/input';
import { Progress } from '@/components/ui/progress';
import { progress, readLimit } from '@/lib/spending';

interface Props {
    label: string;
    hint: string;
    limit: number | null;
    spent: number;
    /** Why the server didn't save it. */
    problem?: string;
    onSave: (limit: number | null) => void;
}

/** What may be spent in a month. It saves by itself when they leave it. */
export default function LimitField({ limit, spent, ...props }: Props) {
    const used = limit === null ? undefined : progress(spent, limit);

    return (
        <div className="space-y-3">
            {/* Someone may change it on another device... */}
            <Amount key={limit} limit={limit} {...props} />
            {used && (
                <div className="space-y-2">
                    <p className="text-body tabular-nums">{used.text}</p>
                    <Progress aria-label={`Spent: ${used.text}`} value={used.percent} />
                </div>
            )}
        </div>
    );
}

function Amount({ label, hint, limit, problem, onSave }: Omit<Props, 'spent'>) {
    const [text, setText] = useState(() => limit?.toString() ?? '');
    const [isUnclear, setIsUnclear] = useState(false);

    function save() {
        const typed = readLimit(text);
        setIsUnclear(typed === undefined);

        if (typed !== undefined && typed !== limit) {
            onSave(typed);
        }
    }

    return (
        <Field
            label={label}
            hint={hint}
            error={isUnclear ? 'Type an amount in dollars, such as 20.' : problem}
        >
            {(control) => (
                <Input
                    {...control}
                    inputMode="decimal"
                    autoComplete="off"
                    placeholder="No limit"
                    value={text}
                    onChange={(event) => setText(event.target.value)}
                    onBlur={save}
                    onKeyDown={(event) => event.key === 'Enter' && save()}
                />
            )}
        </Field>
    );
}
