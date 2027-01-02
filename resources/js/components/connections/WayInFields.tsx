import EndField from '@/components/connections/EndField';
import { SecretField } from '@/components/connections/SecretFields';
import Field from '@/components/Field';
import { Input } from '@/components/ui/input';
import type { ServerSignIn } from '@/lib/types';

interface Values {
    header_name: string;
    secret: string;
    expires_on: string;
}

interface Props extends Values {
    signIn: ServerSignIn;
    /** What this server calls its token. */
    tokenLabel?: string;
    /** Whether `git` and `gh` on the computers of nanos get it too. */
    onComputers?: boolean;
    errors: Partial<Record<keyof Values, string>>;
    onChange: (field: keyof Values, value: string) => void;
}

/** The token or header, for a server that wants one. */
export default function WayInFields(props: Props) {
    const {
        signIn,
        tokenLabel = 'Token',
        onComputers,
        header_name,
        secret,
        expires_on,
        errors,
        onChange,
    } = props;

    if (signIn === 'none') {
        return null;
    }

    const header = signIn === 'header';

    return (
        <>
            {header && (
                <Field label="Header name" error={errors.header_name}>
                    {(control) => (
                        <Input
                            {...control}
                            value={header_name}
                            autoComplete="off"
                            spellCheck={false}
                            placeholder="X-Api-Key"
                            maxLength={100}
                            required
                            onChange={(event) => onChange('header_name', event.target.value)}
                        />
                    )}
                </Field>
            )}
            <SecretField
                label={header ? 'Header value' : tokenLabel}
                hint={`Stored encrypted and only sent to ${
                    onComputers ? 'this server and your nanos’ computers' : 'this server'
                }. You can replace it, but not see it again.`}
                value={secret}
                error={errors.secret}
                onChange={(value) => onChange('secret', value)}
            />
            <EndField
                value={expires_on}
                error={errors.expires_on}
                onChange={(value) => onChange('expires_on', value)}
            />
        </>
    );
}
