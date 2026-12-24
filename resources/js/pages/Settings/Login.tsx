import { Head } from '@inertiajs/react';
import { useRef, useState } from 'react';

import ConfirmDialog from '@/components/login/ConfirmDialog';
import Devices from '@/components/login/Devices';
import Passkeys from '@/components/login/Passkeys';
import PasswordForm from '@/components/login/PasswordForm';
import { passkeySupport } from '@/lib/passkeys';
import type { LoggedInDevice, SavedPasskey } from '@/lib/types';

interface Props {
    /** The server's address, if passkeys can work there. */
    passkeyOrigin: string | null;
    passkeys: SavedPasskey[];
    devices: LoggedInDevice[];
    currentDevice: number | null;
}

export default function Login({ passkeyOrigin, passkeys, devices, currentDevice }: Props) {
    /** What waits until they showed that it's them. An answer may come after they cancelled. */
    const waiting = useRef<() => void>(undefined);
    const [asking, setAsking] = useState(false);

    function confirm(then: () => void) {
        waiting.current = then;
        setAsking(true);
    }

    function close() {
        waiting.current = undefined;
        setAsking(false);
    }

    return (
        <div className="space-y-8">
            <Head title="Login" />
            <Passkeys origin={passkeyOrigin} passkeys={passkeys} confirm={confirm} />
            <PasswordForm confirm={confirm} />
            <Devices devices={devices} current={currentDevice} confirm={confirm} />
            <ConfirmDialog
                open={asking}
                hasPasskey={
                    passkeySupport(passkeyOrigin) === 'ready' &&
                    passkeys.some(({ elsewhere }) => !elsewhere)
                }
                onClose={close}
                onConfirmed={() => {
                    const then = waiting.current;
                    close();
                    then?.();
                }}
            />
        </div>
    );
}
