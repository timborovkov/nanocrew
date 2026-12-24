import type { ReactNode } from 'react';

import { Checkbox } from '@/components/ui/checkbox';
import { Label } from '@/components/ui/label';
import { cn } from '@/lib/utils';

interface Props {
    checked: boolean;
    disabled?: boolean;
    className?: string;
    onChange: (checked: boolean) => void;
    children: ReactNode;
}

/** One thing that comes over or stays behind. */
export default function Tick({ checked, disabled, className, onChange, children }: Props) {
    return (
        <Label
            className={cn(
                'items-start gap-3 text-body leading-normal font-normal pointer-coarse:min-h-10',
                className,
            )}
        >
            <Checkbox
                className="mt-1"
                checked={checked}
                disabled={disabled}
                onCheckedChange={onChange}
            />
            <span className="min-w-0 flex-1 wrap-anywhere">{children}</span>
        </Label>
    );
}
