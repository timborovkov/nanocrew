// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { Input as InputPrimitive } from '@base-ui/react/input';
import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';
import { EyeIcon, EyeOffIcon } from 'lucide-react';
import * as React from 'react';
import type { FieldSize } from '@/lib/control-size';
import { controlHeight } from '@/lib/control-size';

type InputProps = Omit<React.ComponentProps<'input'>, 'size'> & {
    size?: FieldSize;
};

const inputClass =
    // off-scale: 16px below md stops iOS Safari zooming into a focused field.
    'w-full min-w-0 rounded-lg border border-input bg-transparent dark:bg-input/30 px-3 py-1 text-[16px]/6 text-foreground transition-colors outline-none file:inline-flex file:h-6 file:border-0 file:bg-transparent file:text-body file:font-medium file:text-foreground placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:pointer-events-none disabled:cursor-not-allowed disabled:bg-input/50 disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 md:text-body dark:disabled:bg-input/80 dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40';

const inputSize: Record<FieldSize, string> = {
    sm: controlHeight.sm,
    default: controlHeight.default,
    lg: controlHeight.lg,
    xl: `${controlHeight.xl} rounded-xl px-4 md:text-body-lg`,
};

function Input({ className, type, size = 'default', ...props }: InputProps) {
    if (type === 'password') return <HiddenInput className={className} size={size} {...props} />;
    return (
        <InputPrimitive
            type={type}
            data-slot="input"
            data-size={size}
            className={cn(inputClass, inputSize[size], className)}
            {...props}
        />
    );
}

/**
 * A field whose value is hidden, with a button that shows it. The caller's classes go on the
 * input like any other field. The input is a block, so its margins pass through the wrapper and
 * the button stays centred on the field.
 */
function HiddenInput({
    className,
    size = 'default',
    disabled,
    ...props
}: Omit<InputProps, 'type'>) {
    const [shown, setShown] = React.useState(false);
    const visible = shown && !disabled;
    return (
        <div data-slot="input-reveal" className="relative w-full min-w-0">
            <InputPrimitive
                type={visible ? 'text' : 'password'}
                data-slot="input"
                data-size={size}
                disabled={disabled}
                className={cn(
                    inputClass,
                    inputSize[size],
                    'block',
                    className,
                    size === 'xl' ? 'pr-12' : 'pr-9',
                )}
                {...props}
            />
            <Button
                type="button"
                variant="ghost"
                size={size === 'xl' ? 'icon' : 'icon-sm'}
                disabled={disabled}
                aria-label={visible ? 'Hide password' : 'Show password'}
                // A click leaves the caret in the field; the keyboard still reaches the button.
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => setShown((current) => !current)}
                className={cn(
                    'absolute inset-y-0 my-auto text-muted-foreground',
                    size === 'xl' ? 'right-2' : 'right-1',
                )}
            >
                {visible ? <EyeOffIcon /> : <EyeIcon />}
            </Button>
        </div>
    );
}

export { Input };
