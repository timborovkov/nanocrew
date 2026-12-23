import { Link } from '@inertiajs/react';

import { waitingText } from '@/lib/teamwork';
import type { Teamwork } from '@/lib/types';

/** Says who a chat waits for, and where to go if that needs the owner. */
export default function WaitingNote({ teamwork }: { teamwork: Teamwork }) {
    const text = waitingText(teamwork);
    const { stuck } = teamwork;

    return (
        text && (
            <p role="status" data-from="tool" className="chat-tool wrap-anywhere">
                {text}.{' '}
                {stuck && (
                    <Link
                        href={
                            stuck.group_id ? `/groups/${stuck.group_id}` : `/nanos/${stuck.nano_id}`
                        }
                        className="rounded-sm text-warning underline underline-offset-3 outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    >
                        {stuck.name} needs your OK
                    </Link>
                )}
            </p>
        )
    );
}
