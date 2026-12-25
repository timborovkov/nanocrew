import { VideoIcon } from 'lucide-react';
import { useState } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { leaveMeeting, meetingStatus } from '@/lib/meetings';
import type { Meeting } from '@/lib/types';

/** A meeting the nano is in, right above where its owner writes. */
export default function MeetingCard({ meeting }: { meeting: Meeting }) {
    const [problem, setProblem] = useState<string>();
    const canLeave = ['joining', 'waiting', 'listening'].includes(meeting.status);

    return (
        <section aria-label={`${meeting.platform} meeting`} className="chat-column pb-2">
            <div className="flex items-center gap-2 rounded-xl border bg-card py-1.5 pr-1.5 pl-3 text-body-sm">
                <VideoIcon aria-hidden="true" className="size-4 shrink-0" />
                <div className="min-w-0 flex-1 py-1">
                    <p className="truncate font-medium">{meeting.platform} meeting</p>
                    <p role="status" className="wrap-anywhere text-muted-foreground">
                        {meetingStatus(meeting)}
                    </p>
                </div>
                {canLeave && (
                    <Button
                        variant="secondary"
                        size="sm"
                        onClick={() => {
                            setProblem(undefined);
                            leaveMeeting(meeting.id, setProblem);
                        }}
                    >
                        Leave
                    </Button>
                )}
            </div>
            <Problem text={problem} className="mt-2" />
        </section>
    );
}
