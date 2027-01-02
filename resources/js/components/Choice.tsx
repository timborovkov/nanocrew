import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from '@/components/ui/select';
import { cn } from '@/lib/utils';

interface Props<Value> {
    value: Value;
    options: readonly { value: Value; label: string }[];
    size?: 'default' | 'sm';
    /** Without an edge, for the end of a row in a list. */
    isQuiet?: boolean;
    disabled?: boolean;
    className?: string;
    id?: string;
    'aria-label'?: string;
    'aria-invalid'?: boolean;
    'aria-describedby'?: string;
    onChange: (value: Value) => void;
}

/** Picks one of a few. */
export default function Choice<Value extends string | number>({
    value,
    options,
    disabled,
    isQuiet = false,
    className,
    onChange,
    ...trigger
}: Props<Value>) {
    return (
        <Select
            items={options}
            value={value}
            disabled={disabled}
            onValueChange={(next: Value | null) => next !== null && onChange(next)}
        >
            <SelectTrigger
                {...trigger}
                className={cn(
                    'w-full',
                    isQuiet &&
                        'w-auto border-transparent text-muted-foreground hover:bg-muted hover:text-foreground dark:bg-transparent',
                    className,
                )}
            >
                <SelectValue />
            </SelectTrigger>
            <SelectContent>
                {options.map((option) => (
                    <SelectItem key={option.value} value={option.value}>
                        {option.label}
                    </SelectItem>
                ))}
            </SelectContent>
        </Select>
    );
}
