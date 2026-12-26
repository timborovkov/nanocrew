// From shadcn/ui (https://github.com/shadcn-ui/ui), MIT. Changed for Nanocrew.
import { Input as InputPrimitive } from '@base-ui/react/input';
import { EyeIcon, EyeOffIcon } from 'lucide-react';
import { useState } from 'react';
import type { ComponentProps } from 'react';

import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

interface Props extends Omit<ComponentProps<'input'>, 'size'> {
    size?: 'default' | 'lg';
}

function Input({ type, ...props }: Props) {
    return type === 'password' ? <SecretInput {...props} /> : <PlainInput type={type} {...props} />;
}

/** A field that shows dots, until someone presses the eye at its end to read what's in it. */
function SecretInput({ className, disabled, ...props }: Props) {
    const [isReadable, setIsReadable] = useState(false);
    const Eye = isReadable ? EyeOffIcon : EyeIcon;

    return (
        // Both are in the same cell, with the button on top at the end...
        <div className="grid items-center *:col-start-1 *:row-start-1">
            <PlainInput
                {...props}
                type={isReadable ? 'text' : 'password'}
                disabled={disabled}
                className={cn('pr-9 pointer-coarse:pr-11', className)}
            />
            <Button
                variant="ghost"
                size="icon-sm"
                disabled={disabled}
                aria-label="Show what you typed"
                aria-pressed={isReadable}
                className="mr-0.5 justify-self-end text-muted-foreground"
                onClick={() => setIsReadable((was) => !was)}
            >
                <Eye />
            </Button>
        </div>
    );
}

function PlainInput({ className, type, size = 'default', ...props }: Props) {
    return (
        <InputPrimitive
            type={type}
            data-slot="input"
            data-size={size}
            className={cn(
                'h-8 w-full pointer-coarse:min-h-10 data-[size=lg]:h-9 min-w-0 rounded-lg border border-input bg-transparent px-2.5 py-1 text-base transition-colors outline-none file:inline-flex file:h-6 file:border-0 file:bg-transparent file:text-body file:font-medium file:text-foreground placeholder:text-muted-foreground focus:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:pointer-events-none disabled:cursor-not-allowed disabled:bg-input/50 disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 md:text-body dark:bg-input/30 dark:disabled:bg-input/80 dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40',
                className,
            )}
            {...props}
        />
    );
}

export { Input };
