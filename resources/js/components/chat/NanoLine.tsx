import { Link } from '@inertiajs/react';
import { UsersIcon } from 'lucide-react';

import ToolLine from '@/components/chat/ToolLine';
import type { NanoDeed } from '@/lib/managing';

/** What a nano did to another one, with the way there. */
export default function NanoLine({ deed: { id, text } }: { deed: NanoDeed }) {
    return (
        <ToolLine
            icon={UsersIcon}
            title={text}
            status={
                <Link
                    href={`/nanos/${id}`}
                    aria-label={`Open, ${text}`}
                    // Room for a finger below it, so the links of several lines never lie on each other...
                    className="inline-block rounded-sm text-link underline underline-offset-3 outline-none hover:decoration-2 focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:pb-5"
                >
                    Open
                </Link>
            }
        />
    );
}
