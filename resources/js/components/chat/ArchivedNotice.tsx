import { router } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import type { Nano } from '@/lib/types';

/** Takes the message box's place while a nano is set aside. */
export default function ArchivedNotice({ nano }: { nano: Nano }) {
    return (
        <div className="chat-column pb-3 md:pb-4">
            <div className="chat-box flex items-center justify-between gap-4 pl-4">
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
