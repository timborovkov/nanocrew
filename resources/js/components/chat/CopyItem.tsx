import { CheckIcon, CopyIcon } from 'lucide-react';
import { useState } from 'react';

import { DropdownMenuItem } from '@/components/ui/dropdown-menu';
import { copyText } from '@/lib/clipboard';

interface Props {
    read: () => string;
    className?: string;
}

/** Copies from a menu, which stays open for a moment to say whether it worked. */
export default function CopyItem({ read, className }: Props) {
    const [result, setResult] = useState<'copied' | 'failed'>();

    async function copy() {
        setResult((await copyText(read())) ? 'copied' : 'failed');
        setTimeout(() => setResult(undefined), 1500);
    }

    return (
        <DropdownMenuItem closeOnClick={false} className={className} onClick={() => void copy()}>
            {result === 'copied' ? <CheckIcon /> : <CopyIcon />}
            <span role="status">
                {result === 'copied' ? 'Copied' : result === 'failed' ? 'Couldn’t copy' : 'Copy'}
            </span>
        </DropdownMenuItem>
    );
}
