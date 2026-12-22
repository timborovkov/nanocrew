import { router } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import type { Nano } from '@/lib/types';

/** Takes the message box's place while a nano is set aside. */
export default function ArchivedNotice({ nano }: { nano: Nano }) {
    return (
        <div className="relative z-10 -mt-7 px-3 pb-4 md:px-[max(1.5rem,calc((100%-60.5rem)/2))] md:pb-6">
            <div className="flex items-center justify-between gap-4 rounded-[26px] border bg-card py-2 pr-2 pl-5">
                <p className="text-body text-muted-foreground">
                    {nano.name} is archived. Restore it to send messages.
                </p>
                <Button
                    variant="secondary"
                    onClick={() =>
                        router.delete(`/nanos/${nano.id}/archive`, {
                            preserveScroll: true,
                            preserveState: true,
                        })
                    }
                >
                    Restore
                </Button>
            </div>
        </div>
    );
}
