import Field from '@/components/Field';
import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from '@/components/ui/select';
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
            <Choose
                label="Dates"
                choices={RANGES}
                value={shown.range}
                onChange={(range) => show({ range })}
            />
            <Choose
                label="Nano"
                choices={withAll('All nanos', usage.nano_choices, shown.nano)}
                value={shown.nano}
                onChange={(nano) => show({ nano })}
            />
            <Choose
                label="Model"
                choices={withAll('All models', usage.model_choices, shown.model)}
                value={shown.model}
                onChange={(model) => show({ model })}
            />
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

interface ChooseProps {
    label: string;
    choices: UsageChoice[];
    value: string;
    onChange: (value: string) => void;
}

function Choose({ label, choices, value, onChange }: ChooseProps) {
    return (
        <Field label={label}>
            {(control) => (
                <Select
                    items={choices}
                    value={value}
                    onValueChange={(next) => onChange(next ?? EVERYTHING)}
                >
                    <SelectTrigger {...control} className="w-full">
                        <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                        {choices.map((choice) => (
                            <SelectItem key={choice.value} value={choice.value}>
                                {choice.label}
                            </SelectItem>
                        ))}
                    </SelectContent>
                </Select>
            )}
        </Field>
    );
}
