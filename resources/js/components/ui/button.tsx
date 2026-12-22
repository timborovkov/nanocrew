// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { buttonVariants } from '@/components/ui/button-variants';
import { Button as ButtonPrimitive } from '@base-ui/react/button';
import { stateClassName } from '@/lib/utils';
import type { VariantProps } from 'class-variance-authority';

function Button({
    className,
    variant = 'default',
    size = 'default',
    ...props
}: ButtonPrimitive.Props & VariantProps<typeof buttonVariants>) {
    return (
        <ButtonPrimitive
            data-slot="button"
            className={stateClassName(buttonVariants({ variant, size }), className)}
            {...props}
        />
    );
}

export { Button };
