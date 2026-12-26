import { router } from '@inertiajs/react';
import { useState } from 'react';

import Setting from '@/components/settings/Setting';
import ConfirmButton from '@/components/ConfirmButton';
import SsoLogin from '@/components/login/SsoLogin';
import Problem from '@/components/Problem';
import { inBackground, orSay } from '@/lib/saves';
import type { SsoCard } from '@/lib/types';
import { withConfirm } from '@/lib/with-confirm';

const URL = '/settings/login/sso';

interface Props {
    sso: SsoCard;
    hasPassword: boolean;
    /** Have them show that it's them, and then do this. */
    confirm: (then: () => void) => void;
}

/** Someone's login at the provider, and how to connect it. */
export default function SsoAccount({ sso, hasPassword, confirm }: Props) {
    const [failure, setFailure] = useState<string>();

    function disconnect() {
        withConfirm(confirm, (ask) => {
            setFailure(undefined);
            router.delete(URL, {
                ...inBackground,
                ...orSay(setFailure),
                onError: (errors) => (errors.confirm ? ask() : setFailure(errors.sso)),
            });
        });
    }

    return (
        <Setting
            id="sso"
            title={sso.name}
            about={
                <>
                    {sso.connected
                        ? `You can log in with your ${sso.name} account${sso.email ? `, ${sso.email}` : ''}.`
                        : `Connect your ${sso.name} account to log in with it.`}
                    {sso.required && ' Everyone here has to.'}
                    {sso.connected &&
                        !sso.required &&
                        !hasPassword &&
                        ' To disconnect it, set a password first.'}
                </>
            }
        >
            {!sso.connected && (
                <SsoLogin
                    label={`Connect ${sso.name}`}
                    action={URL}
                    variant="default"
                    size="default"
                    confirm={confirm}
                />
            )}
            {sso.connected && !sso.required && hasPassword && (
                <ConfirmButton
                    label="Disconnect"
                    title={`Disconnect ${sso.name}?`}
                    action="Disconnect"
                    onConfirm={disconnect}
                >
                    It won’t log you in any more. Your password still does. Browsers that are logged
                    in stay so, until you log out everywhere else.
                </ConfirmButton>
            )}
            <Problem text={failure} className="mt-2" />
        </Setting>
    );
}
