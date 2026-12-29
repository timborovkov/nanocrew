// From shadcn/ui (https://github.com/shadcn-ui/ui), MIT. Changed for Nanocrew.
import { Dialog as DialogPrimitive } from '@base-ui/react/dialog';
import { XIcon } from 'lucide-react';
import type { ComponentProps } from 'react';

import { DialogBack } from '@/components/BackCloses';
import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

function Dialog({ ...props }: DialogPrimitive.Root.Props) {
    return <DialogPrimitive.Root data-slot="dialog" {...props} />;
}

function DialogTrigger({ ...props }: DialogPrimitive.Trigger.Props) {
    return <DialogPrimitive.Trigger data-slot="dialog-trigger" {...props} />;
}

function DialogPortal({ ...props }: DialogPrimitive.Portal.Props) {
    return <DialogPrimitive.Portal data-slot="dialog-portal" {...props} />;
}

function DialogOverlay({ className, ...props }: DialogPrimitive.Backdrop.Props) {
    return (
        <DialogPrimitive.Backdrop
            data-slot="dialog-overlay"
            className={cn(
                'sheet-scrim fixed inset-0 isolate z-50 bg-overlay duration-75 md:supports-backdrop-filter:backdrop-blur-xs md:data-open:animate-in data-open:fade-in-0 md:data-closed:animate-out data-closed:fade-out-0',
                className,
            )}
            {...props}
        />
    );
}

function DialogContent({
    className,
    children,
    showCloseButton = true,
    size = 'sm',
    isFull = false,
    onBack,
    ...props
}: DialogPrimitive.Popup.Props & {
    size?: 'sm' | 'md';
    /** Whether it's as big as the screen on a phone, and no sheet from its bottom. */
    isFull?: boolean;
    showCloseButton?: boolean;
    /** What Back on a phone does, where Escape doesn't close it. */
    onBack?: () => void;
}) {
    return (
        <DialogPortal>
            <DialogOverlay />
            <DialogPrimitive.Popup
                data-slot="dialog-content"
                className={cn(
                    'sheet fixed top-[calc(var(--visible)/2)] left-1/2 max-h-[calc(var(--visible)-2rem-var(--safe-top)-var(--safe-bottom))] z-50 grid w-full grid-cols-1 max-w-[calc(100%-2rem)] -translate-x-1/2 -translate-y-1/2 gap-4 overflow-y-auto rounded-xl bg-popover p-4 text-body text-popover-foreground ring-1 ring-foreground/10 duration-75 outline-none md:data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 md:data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95',
                    !isFull &&
                        'max-sm:top-auto max-sm:bottom-(--keyboard) max-sm:left-0 max-sm:max-w-full max-sm:translate-0 max-sm:rounded-t-4xl max-sm:rounded-b-none max-sm:p-5 max-sm:pb-[calc(1.25rem+var(--safe-bottom))]',
                    size === 'md' ? 'sm:max-w-xl' : 'sm:max-w-sm',
                    className,
                )}
                {...props}
            >
                <DialogBack onBack={onBack} />
                {children}
                {showCloseButton && (
                    <DialogPrimitive.Close
                        data-slot="dialog-close"
                        render={
                            <Button
                                variant="ghost"
                                className="absolute top-2 right-2"
                                size="icon-sm"
                            />
                        }
                    >
                        <XIcon />
                        <span className="sr-only">Close</span>
                    </DialogPrimitive.Close>
                )}
            </DialogPrimitive.Popup>
        </DialogPortal>
    );
}

function DialogHeader({ className, ...props }: ComponentProps<'div'>) {
    return (
        <div
            data-slot="dialog-header"
            className={cn('flex flex-col gap-2', className)}
            {...props}
        />
    );
}

function DialogFooter({
    className,
    showCloseButton = false,
    children,
    ...props
}: ComponentProps<'div'> & {
    showCloseButton?: boolean;
}) {
    return (
        <div
            data-slot="dialog-footer"
            className={cn(
                '-mx-4 -mb-4 flex flex-col-reverse gap-2 rounded-b-xl border-t bg-muted/50 p-4 max-sm:-mx-5 max-sm:-mb-[calc(1.25rem+var(--safe-bottom))] max-sm:rounded-none max-sm:px-5 max-sm:pb-[calc(1rem+var(--safe-bottom))] sm:flex-row sm:justify-end',
                className,
            )}
            {...props}
        >
            {children}
            {showCloseButton && (
                <DialogPrimitive.Close render={<Button variant="outline" />}>
                    Close
                </DialogPrimitive.Close>
            )}
        </div>
    );
}

function DialogTitle({ className, ...props }: DialogPrimitive.Title.Props) {
    return (
        <DialogPrimitive.Title
            data-slot="dialog-title"
            className={cn('pr-8 text-heading3 font-medium wrap-anywhere', className)}
            {...props}
        />
    );
}

function DialogDescription({ className, ...props }: DialogPrimitive.Description.Props) {
    return (
        <DialogPrimitive.Description
            data-slot="dialog-description"
            className={cn(
                'text-body wrap-anywhere text-muted-foreground *:[a]:underline *:[a]:underline-offset-3 *:[a]:hover:text-foreground',
                className,
            )}
            {...props}
        />
    );
}

export {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
    DialogTrigger,
};
