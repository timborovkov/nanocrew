import { router } from '@inertiajs/react';
import { useState } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { orSay } from '@/lib/saves';
import { withConfirm } from '@/lib/with-confirm';

interface Props {
    label: string;
    /** Where it starts. The answer sends the browser on to the provider. */
    action?: string;
    variant?: 'default' | 'secondary';
    size?: 'default' | 'lg';
    /** Have them show that it's them first, where that's needed. */
    confirm?: (then: () => void) => void;
}

const NOBODY = () => undefined;

export default function SsoLogin({
    label,
    action = '/login/sso',
    variant = 'secondary',
    size = 'lg',
    confirm,
}: Props) {
    const [busy, setBusy] = useState(false);
    const [failure, setFailure] = useState<string>();

    function start() {
        withConfirm(confirm ?? NOBODY, (ask) => {
            setFailure(undefined);
            router.post(
                action,
                {},
                {
                    preserveScroll: true,
                    preserveState: true,
                    ...orSay(() => setFailure('That didn’t work. Try again in a moment.')),
                    onStart: () => setBusy(true),
                    onFinish: () => setBusy(false),
                    onError: (errors) => {
                        if (errors.confirm && confirm) {
                            ask();
                        } else {
                            setFailure(errors.sso);
                        }
                    },
                },
            );
        });
    }

    return (
        <div className="space-y-2">
            <Button
                type="button"
                variant={variant}
                size={size}
                className={size === 'lg' ? 'w-full' : undefined}
                disabled={busy}
                onClick={start}
            >
                {label}
            </Button>
            <Problem text={failure} />
        </div>
    );
}
