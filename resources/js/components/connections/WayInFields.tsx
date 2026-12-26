import { SecretField } from '@/components/connections/SecretFields';
import Field from '@/components/Field';
import { Input } from '@/components/ui/input';
import type { ServerSignIn } from '@/lib/types';

interface Values {
    header_name: string;
    secret: string;
}

interface Props extends Values {
    signIn: ServerSignIn;
    /** What this server calls its token. */
    tokenLabel?: string;
    errors: Partial<Record<keyof Values, string>>;
    onChange: (field: keyof Values, value: string) => void;
}

/** The token or header, for a server that wants one. */
export default function WayInFields({
    signIn,
    tokenLabel = 'Token',
    header_name,
    secret,
    errors,
    onChange,
}: Props) {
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
                hint="Stored encrypted and only sent to this server. You can replace it, but not see it again."
                value={secret}
                error={errors.secret}
                onChange={(value) => onChange('secret', value)}
            />
        </>
    );
}
