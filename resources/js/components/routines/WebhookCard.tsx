import CopyLine from '@/components/CopyLine';
import EventDoor from '@/components/routines/EventDoor';
import { whyRefused } from '@/lib/routines';
import type { Routine } from '@/lib/types';

interface Props {
    routine: Routine;
    archived: boolean;
}

/** Lets another app start a routine. */
export default function WebhookCard({ routine, archived }: Props) {
    const { id, webhook_id, webhook_version: version, webhook_has_key: hasKey } = routine;

    return (
        <EventDoor
            title="Webhook"
            intro="Lets another app start this routine and send it something to work with."
            url={`/routines/${id}/webhook`}
            door={{ id: webhook_id, version, hasKey }}
            noun="webhook"
            keyName="key"
            refused={whyRefused(routine, archived)}
        >
            {(key) => (
                <>
                    <CopyLine
                        label="POST to"
                        text={`${window.location.origin}/api/webhooks/${webhook_id}`}
                    />
                    {key && (
                        <CopyLine label="With this header" text={`Authorization: Bearer ${key}`} />
                    )}
                </>
            )}
        </EventDoor>
    );
}
