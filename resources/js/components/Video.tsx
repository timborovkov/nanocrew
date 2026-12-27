import { DownloadIcon } from 'lucide-react';
import { useState } from 'react';

import { buttonVariants } from '@/components/ui/button-variants';
import { cn } from '@/lib/utils';

interface Props {
    src: string;
    label: string;
    /** Shown if it can't be played, because it's gone or this browser can't. */
    problem: string;
    /** Whether it has a button of its own to save it. */
    download?: boolean;
    className?: string;
}

/** A video that someone starts themselves. Recordings of a screen have no sound. */
export default function Video({ src, label, problem, download = false, className }: Props) {
    const [failed, setFailed] = useState(false);

    if (failed) {
        return <p className="px-3 py-2 text-body-sm text-muted-foreground">{problem}</p>;
    }

    return (
        <div className="space-y-2">
            {/* The time in the address has phones show the first picture instead of nothing. */}
            <video
                src={`${src}#t=0.01`}
                aria-label={label}
                controls
                muted
                playsInline
                preload="metadata"
                className={cn('w-full rounded-lg border bg-chat-nano', className)}
                onError={() => setFailed(true)}
            />
            {download && (
                <a
                    href={src}
                    download
                    className={buttonVariants({ variant: 'secondary', size: 'sm' })}
                >
                    <DownloadIcon />
                    Download video
                </a>
            )}
        </div>
    );
}
