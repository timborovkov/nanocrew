import { Button } from '@/components/ui/button';
import { useOnline } from '@/lib/online';
import { useIsOld } from '@/lib/updates';

/** A line above everything, for what's going on with the app itself. */
export default function AppNotice() {
    const isOnline = useOnline();
    const isOld = useIsOld();
    const text = isOnline
        ? isOld && 'Nanocrew was updated. Reload when you’re done here.'
        : 'You’re offline. What you type here is kept until you’re back.';

    return (
        <div role="status" className="shrink-0 print:hidden">
            {text && (
                <div className="flex items-center justify-center gap-3 border-b bg-card pt-[calc(0.5rem+var(--safe-top))] pr-[calc(1rem+var(--safe-right))] pb-2 pl-[calc(1rem+var(--safe-left))] text-body-sm">
                    <p>{text}</p>
                    {isOnline && (
                        <Button
                            variant="secondary"
                            size="sm"
                            onClick={() => window.location.reload()}
                        >
                            Reload
                        </Button>
                    )}
                </div>
            )}
        </div>
    );
}
