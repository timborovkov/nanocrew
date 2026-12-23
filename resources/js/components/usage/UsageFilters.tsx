import Choice from '@/components/Choice';
import Field from '@/components/Field';
import type { UsageChoice, UsageReport } from '@/lib/types';
import { EVERYTHING, type UsageChoices } from '@/lib/usage';

const RANGES: UsageChoice[] = [
    { value: 'today', label: 'Today' },
    { value: 'week', label: '7 days' },
    { value: 'month', label: '30 days' },
    { value: 'all', label: 'All time' },
];

interface UsageFiltersProps {
    usage: UsageReport;
    /** What they chose, which the report can still be on its way to. */
    shown: UsageChoices;
    onShow: (choices: UsageChoices) => void;
}

export default function UsageFilters({ usage, shown, onShow }: UsageFiltersProps) {
    const show = (change: Partial<UsageChoices>) => onShow({ ...shown, ...change });

    return (
        <div className="grid gap-3 sm:grid-cols-3">
            <Field label="Dates">
                {(control) => (
                    <Choice
                        {...control}
                        value={shown.range}
                        options={RANGES}
                        onChange={(range) => show({ range })}
                    />
                )}
            </Field>
            <Field label="Nano">
                {(control) => (
                    <Choice
                        {...control}
                        value={shown.nano}
                        options={withAll('All nanos', usage.nano_choices, shown.nano)}
                        onChange={(nano) => show({ nano })}
                    />
                )}
            </Field>
            <Field label="Model">
                {(control) => (
                    <Choice
                        {...control}
                        value={shown.model}
                        options={withAll('All models', usage.model_choices, shown.model)}
                        onChange={(model) => show({ model })}
                    />
                )}
            </Field>
        </div>
    );
}

/** Other dates can leave out the one that's chosen, so it stays in the list. */
function withAll(all: string, choices: UsageChoice[], chosen: string): UsageChoice[] {
    const missing = chosen && !choices.some(({ value }) => value === chosen);

    return [
        { value: EVERYTHING, label: all },
        ...choices,
        ...(missing ? [{ value: chosen, label: 'Not used on these dates' }] : []),
    ];
}
