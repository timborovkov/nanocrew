// From shadcn/ui (https://github.com/shadcn-ui/ui), MIT. Changed for Nanocrew.
import { ContextMenu as ContextMenuPrimitive } from '@base-ui/react/context-menu';

import { SHEET_LOOK, SHEET_PLACE, SHEET_SCRIM, SheetGrip } from '@/components/ui/sheet';
import { cn } from '@/lib/utils';

function ContextMenu({ ...props }: ContextMenuPrimitive.Root.Props) {
    return <ContextMenuPrimitive.Root data-slot="context-menu" {...props} />;
}

function ContextMenuTrigger({ className, ...props }: ContextMenuPrimitive.Trigger.Props) {
    return (
        <ContextMenuPrimitive.Trigger
            data-slot="context-menu-trigger"
            className={cn('select-none', className)}
            {...props}
        />
    );
}

/** What's in it are the items of a `DropdownMenu`. */
function ContextMenuContent({ className, children, ...props }: ContextMenuPrimitive.Popup.Props) {
    return (
        <ContextMenuPrimitive.Portal>
            <ContextMenuPrimitive.Backdrop className={SHEET_SCRIM} />
            <ContextMenuPrimitive.Positioner
                className={cn('isolate z-50 outline-none', SHEET_PLACE)}
            >
                <ContextMenuPrimitive.Popup
                    data-slot="context-menu-content"
                    className={cn(
                        'z-50 max-h-(--available-height) min-w-36 origin-(--transform-origin) overflow-x-hidden overflow-y-auto rounded-lg bg-popover p-1 text-popover-foreground shadow-md ring-1 ring-foreground/10 duration-75 outline-none md:data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 md:data-closed:animate-out data-closed:overflow-hidden data-closed:fade-out-0 data-closed:zoom-out-95',
                        className,
                        SHEET_LOOK,
                    )}
                    {...props}
                >
                    <SheetGrip />
                    {children}
                </ContextMenuPrimitive.Popup>
            </ContextMenuPrimitive.Positioner>
        </ContextMenuPrimitive.Portal>
    );
}

export { ContextMenu, ContextMenuTrigger, ContextMenuContent };
