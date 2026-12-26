import Field from '@/components/Field';
import { Input } from '@/components/ui/input';
import { SecretField } from '@/components/connections/SecretFields';

interface Props {
    clientId: string;
    clientSecret: string;
    errors: { client_id?: string; client_secret?: string };
    hint?: string;
    /** Whether there's a secret already. */
    saved?: boolean;
    onChange: (field: 'client_id' | 'client_secret', value: string) => void;
}

/** What someone copies from the company they registered an app with. */
export default function RegisteredFields(props: Props) {
    const { clientId, clientSecret, errors, hint, saved, onChange } = props;

    return (
        <>
            <Field label="Client ID" hint={hint} error={errors.client_id}>
                {(control) => (
                    <Input
                        {...control}
                        value={clientId}
                        autoComplete="off"
                        spellCheck={false}
                        maxLength={2000}
                        required
                        onChange={(event) => onChange('client_id', event.target.value)}
                    />
                )}
            </Field>
            <SecretField
                label="Client secret"
                hint="Stored encrypted, and never shown again."
                saved={saved}
                value={clientSecret}
                error={errors.client_secret}
                onChange={(value) => onChange('client_secret', value)}
            />
        </>
    );
}
