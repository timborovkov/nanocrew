import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import { buttonVariants } from '@/components/ui/button-variants';
import { Spinner } from '@/components/ui/spinner';
import { fileUrl, looksLikeImage } from '@/lib/workspace';
import type { Computer, Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    path: string;
    preview: Computer['preview'];
    disabled: boolean;
    /** Missing if it can't be deleted now. */
    onRemove?: () => void;
}

export default function FilePreview({ nano, path, preview, disabled, onRemove }: Props) {
    const [image, setImage] = useState(() => looksLikeImage(path));

    return (
        <div className="space-y-3">
            {image ? (
                <img
                    src={fileUrl(nano.id, path, '/image')}
                    alt={path}
                    className="w-full rounded-xl border bg-muted"
                    onError={() => setImage(false)}
                />
            ) : (
                <Text preview={preview} />
            )}
            <div className="flex gap-2">
                <a
                    href={fileUrl(nano.id, path)}
                    download
                    className={buttonVariants({ variant: 'secondary', size: 'sm' })}
                >
                    Download
                </a>
                {onRemove && (
                    <ConfirmButton
                        label="Delete"
                        title={`Delete ${path.split('/').pop()}?`}
                        action="Delete file"
                        size="sm"
                        disabled={disabled}
                        onConfirm={onRemove}
                    >
                        This can’t be undone.
                    </ConfirmButton>
                )}
            </div>
        </div>
    );
}

function Text({ preview }: { preview: Computer['preview'] }) {
    if (!preview) {
        return (
            <div className="flex justify-center p-8">
                <Spinner aria-label="Loading" />
            </div>
        );
    }

    if (preview.text === null) {
        return (
            <p className="rounded-xl border border-dashed p-6 text-center text-body text-muted-foreground">
                No preview for this file. It may be too big, or not text.
            </p>
        );
    }

    return (
        <pre className="max-h-96 overflow-auto rounded-xl border bg-card p-3 font-mono text-body-sm break-words whitespace-pre-wrap">
            {preview.text || 'This file is empty.'}
        </pre>
    );
}
