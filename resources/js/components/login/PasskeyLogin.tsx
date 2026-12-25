import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { askForPasskey } from '@/lib/passkeys';
import type { PasskeyRequest } from '@/lib/passkeys';
import { usePasskey } from '@/lib/use-passkey';

/** Logs in whoever their device says they are, so they type nothing. */
export default function PasskeyLogin() {
    const { start, busy, error } = usePasskey<PasskeyRequest>('/login/passkey');

    return (
        <div className="space-y-2">
            <Button
                variant="secondary"
                size="lg"
                className="w-full"
                disabled={busy}
                onClick={() => start({ respond: askForPasskey })}
            >
                Log in with a passkey
            </Button>
            <Problem text={error} />
        </div>
    );
}
