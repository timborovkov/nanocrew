import { Head, usePage } from '@inertiajs/react';
import { useState } from 'react';

import Intro from '@/components/settings/Intro';
import ConfirmDialog from '@/components/login/ConfirmDialog';
import Devices from '@/components/login/Devices';
import Passkeys from '@/components/login/Passkeys';
import PasswordForm from '@/components/login/PasswordForm';
import SsoAccount from '@/components/login/SsoAccount';
import Problem from '@/components/Problem';
import { passkeySupport } from '@/lib/passkeys';
import type { LoggedInDevice, SavedPasskey, SsoCard } from '@/lib/types';
import { useConfirm } from '@/lib/use-confirm';

interface Props {
    /** The server's address, if passkeys can work there. */
    passkeyOrigin: string | null;
    passkeys: SavedPasskey[];
    devices: LoggedInDevice[];
    currentDevice: number | null;
    hasPassword: boolean;
    /** Nothing while the install has no single sign-on. */
    sso: SsoCard | null;
}

export default function Login({
    passkeyOrigin,
    passkeys,
    devices,
    currentDevice,
    hasPassword,
    sso,
}: Props) {
    // Kept, because the page reads its props again soon after it opens, and this is gone then...
    const [{ problem }] = useState(usePage().flash);
    const { confirm, dialog } = useConfirm();

    return (
        <>
            <Head title="Login" />
            <Intro>How you log in, and where you are.</Intro>
            {typeof problem === 'string' && <Problem text={problem} className="mb-8" />}
            {sso && <SsoAccount sso={sso} hasPassword={hasPassword} confirm={confirm} />}
            <Passkeys
                origin={passkeyOrigin}
                passkeys={passkeys}
                onlyWay={sso?.required ? sso.name : undefined}
                confirm={confirm}
            />
            <PasswordForm isFirst={!hasPassword} confirm={confirm} />
            <Devices devices={devices} current={currentDevice} confirm={confirm} />
            <ConfirmDialog
                {...dialog}
                hasPassword={hasPassword}
                provider={sso?.connected ? sso.name : undefined}
                hasPasskey={
                    passkeySupport(passkeyOrigin) === 'ready' &&
                    passkeys.some(({ elsewhere }) => !elsewhere)
                }
            />
        </>
    );
}
